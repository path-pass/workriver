//! The teamlead plans a line, gives work to agents and follows their starts.
use super::*;
use super::team::made;

#[test]
fn team_plan() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let worker = fx.worker_id.as_str();
    let lead = |args: &[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let show = ["intent","show",i];
    let text = lead(&show);
    for expected in [i,"delegated","the goal of first",fx.team.lead.id.as_str(),fx.line.as_str(),fx.requests[0].as_str(),"feat/x",&sha("a1")] {
        assert!(text.contains(expected),"{expected} missing from {text}");
    }
    let add = ["line","add",i,"--title","changes","--purpose","sign in with a code","--repository",fx.w.remote.as_str(),"--branch","feat/test","--base","main","--worktree","dir"];
    let l = made(&lead(&add),"line ");
    assert_eq!(lead(&["line","edit",&l,"--title","fixed","--worktree","other"]),format!("line {l} edited\n"));
    let text = lead(&show);
    let line = text.lines().find(|r|r.starts_with(&format!("line {l} open"))).unwrap();
    for part in ["\"fixed\"","purpose \"sign in with a code\"","\"feat/test\"","\"main\"","\"other\"",fx.w.remote.as_str()] { assert!(line.contains(part)); }
    let t = made(&lead(&["task","add",i,"--line",&l,"--kind","implement","--title","next","--text","go",
        "--after",fx.implement.as_str(),"--after",fx.blind_task.as_str()]),"task ");
    let edit = ["task","edit",&t,"--title","new","--text","changed"];
    assert_eq!(lead(&edit),format!("task {t} edited\n"));
    let task = task_row(&s,&user,&t);
    assert_eq!(task["line"],l);
    assert_eq!(task["title"],"new");
    assert_eq!(task["text"],"changed");
    assert_eq!(task["after"].as_array().unwrap().len(),2);
    let detail = lead(&["task","show",&t]);
    for id in [&fx.implement,&fx.blind_task] { assert!(detail.contains(&format!("After task {id}"))); }
    let assign = ["task","assign",&t,worker];
    assert_eq!(lead(&assign),format!("task {t} assigned to agent {worker}\n"));
    assert_eq!(task_row(&s,&user,&t)["agent"],worker);
    let r = made(&lead(&["task","add",i,"--line",fx.line.as_str(),"--kind","review","--reviews",&t,"--blind","--title","read","--text","review"]),"task ");
    let new = ["task","assign",&r,"--new","another","--harness","claude","--model","chosen","--dir",fx.data.to_str().unwrap()];
    for args in [&["task","assign",&r,worker][..], &["task","assign",&t,"--new","wrong","--harness","claude"]] {
        assert!(run(&mut agent(port,&fx.teamlead,args),1).starts_with("refused: "));
    }
    for args in [&["task","assign",&r,"--new","a"][..], &["task","assign",&r,worker,"--new","a","--harness","claude"],
        &["task","assign",&r,worker,"--dir","ignored"], &["line","edit",&l,"--repository",fx.w.remote.as_str()]] {
        run(&mut agent(port,&fx.teamlead,args),2);
    }
    let a = made(&lead(&new),&format!("task {r} assigned to agent "));
    let row = agent_row(&s,&user,&a);
    assert_eq!(row["blind"],r);
    assert_eq!(row["model"],"chosen");
    assert_eq!(task_row(&s,&user,&r)["agent"],a);
    // As the present command says it; not twice.
    run(&mut agent(s.port,&fx.teamlead,&["task","drop",&t,"--reason","a","--text","b"]),2);
    let drop_task = ["task","drop",&t,"--reason","superseded by the other one"];
    assert_eq!(lead(&drop_task),format!("task {t} dropped\n"));
    assert_eq!(task_row(&s,&user,&t)["state"],"dropped");
    let shown = lead(&["task","show",&t]);
    assert!(shown.contains("\nNo longer needed: dropped by ") && shown.contains("superseded by the other one"),"{shown}");
    let close = ["line","close",&l,"--text","ready"];
    let handoff = made(&lead(&close),&format!("line {l} closed; handoff "));
    assert!(lead(&show).contains(&handoff));
    let reopen = ["line","reopen",&l];
    run(&mut agent(s.port,&fx.teamlead,&["line","drop",&l]),2);
    let drop_line = ["line","drop",&l,"--text","superseded"];
    assert_eq!(lead(&reopen),format!("line {l} open\n"));
    assert_eq!(lead(&drop_line),format!("line {l} dropped\n"));
    assert!(lead(&show).contains(&format!("line {l} dropped")));
    for args in [&add[..],&edit,&assign,&new,&drop_task,&close,&reopen,&drop_line,&["line","edit",&l,"--title","bad"]] {
        assert!(run(&mut agent(port,&fx.manager,args),1).starts_with("refused: "));
    }
    assert!(run(&mut agent(port,&fx.other_teamlead,&show),1).contains("not_allowed"));
}

#[test]
fn intent_full() {
    let text = "界".repeat(5500);
    let (fx,s,_) = served_up();
    let port = machine_port(&fx,&s);
    let p = fx.w.project.as_str();
    let row = ok(post(s.port,&format!("/api/projects/{p}/intents"),&fx.manager,&json!({"title":"draft","goal":text})));
    let id = row["intent"]["id"].as_str().unwrap();
    let args = ["intent","show",id];
    let part = run(&mut agent(port,&fx.manager,&args),0);
    assert!(part.contains(&format!("[cut: workriver intent show {id} --full]")) && !part.contains(&text));
    assert!(run(agent(port,&fx.manager,&args).arg("--full"),0).contains(&text));
}

pub(super) fn wait_state(s: &Serve, user: &str, id: &str, state: &str) -> Value {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let a = agent_row(s,user,id);
        if a["state"] == state { return a }
        assert!(a["start_error"].is_null() && a["state"] != "closed" && a["state"] != "stopped",
            "{id} ended: {} {}",a["state"],a["start_error"]);
        assert!(Instant::now() < until,"{id} expected {state}, got {}",a["state"]);
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn worker_life() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let (i,p) = (fx.team.intent.as_str(),fx.w.project.as_str());
    let lead = |args: &[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let w = fx.worker_id.as_str();
    let show = ["agent","show",w];
    let old = lead(&show);
    assert!(old.contains("ended") && old.contains("4242") && !old.contains("wr-marker"));
    assert!(!run(&mut agent(port,&fx.manager,&show),0).contains("4242"));
    let start = ["agent","start",i,"helper","--harness","codex","--model","model","--dir",fx.data.to_str().unwrap()];
    let receipt = lead(&start);
    let a = made(&receipt,"agent ");
    assert_eq!(receipt,format!("agent {a} starting\n"));
    let token = settled(&s,&user,&AgentId::parse(&a).unwrap(),0);
    let row = agent_row(&s,&user,&a);
    assert_eq!(row["model"],"model");
    assert_eq!(row["name"],"helper");
    let list = ["agent","list","--project",p,"--intent",i];
    let live = lead(&list);
    assert!(live.contains(&a) && live.contains("generation 1 turn 0"));
    assert!(!live.contains(fx.other.lead.id.as_str()));
    assert!(run(&mut agent(port,&token,&list),0).contains(&a));
    let all = ["agent","list","--project",p];
    assert!(run(&mut agent(port,&fx.manager,&all),0).contains(fx.other.lead.id.as_str()));
    for args in [&all[..],&["agent","show",fx.other.lead.id.as_str()]] {
        assert!(run(&mut agent(port,&fx.teamlead,args),1).contains("not_allowed"));
    }

    let resume = ["agent","resume",w];
    let first = fx.w.n.row_of(&fx.worker_id).generation;
    let g = (first+1).to_string();
    assert_eq!(lead(&resume),format!("agent {w} generation {g} starting\n"));
    settled(&s,&user,&fx.worker_id,first);
    let stale = ["agent","close",w,"--generation",&first.to_string()];
    assert!(run(&mut agent(port,&fx.teamlead,&stale),1).contains("moved"));
    let message = ["chat","post","--intent",i,"--to",&format!("agent:{w}"),"--text","hold"];
    lead(&message);
    let turn = wait_state(&s,&user,w,"working")["turn"].as_u64().unwrap();
    let read = ["agent","read",w];
    let until = Instant::now()+Duration::from_secs(60);
    while !output_back(&s,&user,w,100).iter().any(|r| r["kind"]=="prompt" && r["body"]["text"].as_str().is_some_and(|t|t.contains("hold"))) {
        assert!(Instant::now()<until,"no prompt in the output");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(lead(&read).contains("hold"));
    assert!(run(&mut agent(port,&fx.manager,&read),1).contains("not_allowed"));
    run(agent(port,&fx.teamlead,&read).args(["--limit","201"]),2);
    for (generation,n,expected) in [(first,turn,"not_done"),(first+1,turn+1,"not_done"),(first+1,turn,"effect")] {
        let stop = lead(&["agent","stop",w,"--generation",&generation.to_string(),"--turn",&n.to_string()]);
        let id = made(&stop,&format!("agent {w} stop requested order:"));
        let until = Instant::now()+Duration::from_secs(60);
        loop {
            let state: String = store(&fx).query_row("SELECT state FROM delivery WHERE thing_id=?1",[&id],|r|r.get(0)).unwrap();
            if !matches!(state.as_str(),"waiting"|"begun") {
                assert_eq!(state,expected);
                break
            }
            assert!(Instant::now()<until,"stop not decided");
            std::thread::sleep(Duration::from_millis(100));
        }
        if expected == "not_done" {
            let row = agent_row(&s,&user,w);
            assert_eq!(row["state"],"working");
            assert_eq!(row["turn"],turn);
        }
    }
    wait_state(&s,&user,w,"idle");
    let close = ["agent","close",w,"--generation",&g];
    assert_eq!(lead(&close),format!("agent {w} close waits\n"));
    wait_state(&s,&user,w,"closed");
    assert_eq!(lead(&close),format!("agent {w} close already_closed\n"));
    assert!(run(agent(port,&fx.teamlead,&list).arg("--closed"),0).contains(w));
    assert!(!lead(&list).contains(w));
    for args in [&start[..],&resume,&close,&["agent","stop",w,"--generation",&g,"--turn","1"]] {
        assert!(run(&mut agent(port,&fx.manager,args),1).starts_with("refused: "));
    }
}

#[test]
fn output_rows() {
    let id = AgentId::new();
    let token = workriver::access::Secret::sample();
    let lines = (1..=15).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
    let at = "2026-02-14T01:25:49.000Z";
    let page = json!({"items":[
        {"seq":1,"generation":1,"turn":2,"kind":"message","at":at,"body":{"text":lines}},
        {"seq":2,"generation":1,"turn":2,"kind":"tool","at":at,"body":{"title":"test","phase":"completed","tool":"command","output":"done","input":"private"}},
        {"seq":3,"generation":1,"turn":2,"kind":"request","at":at,"body":{"request":3,"summary":"why","native":"private"}},
        {"seq":4,"generation":1,"turn":2,"kind":"turn","at":at,"body":{"phase":"ended","how":"completed","diff":"private"}},
        {"seq":5,"generation":1,"turn":2,"kind":"tool","at":at,"large":{"body":5000000,"raw":91}},
        {"seq":6,"unreadable":true}],"stopped":"source","upto":"end"}).to_string();
    for limit in [20,200] {
        let socket = TcpListener::bind(("127.0.0.1",0)).unwrap();
        let mut cmd = agent(socket.local_addr().unwrap().port(),token.expose(),&["agent","read",id.as_str()]);
        if limit==200 { cmd.args(["--limit","200"]); }
        let mut child = cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        socket.set_nonblocking(true).unwrap();
        // The kernel completes connect before accept, and the CLI sets its own connect deadline.
        // Wait for a connection, child exit or listener error.
        let mut stream = loop {
            match socket.accept() {
                Ok((stream,_)) => break stream,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => panic!("accept failed: {e}"),
            }
            if child.try_wait().unwrap().is_some() {
                panic!("{}",outcome(child.wait_with_output().unwrap(),0,token.expose()));
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        stream.set_nonblocking(false).unwrap();
        let mut headers = std::io::BufReader::new(&stream).lines().map(Result::unwrap);
        assert_eq!(headers.next().unwrap(),format!("GET /api/agents/{id}/output?limit={limit} HTTP/1.1"));
        assert!(headers.any(|line|line.is_empty()));
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{page}",page.len()).unwrap();
        let text = outcome(child.wait_with_output().unwrap(),0,token.expose());
        assert!(text.starts_with("1 2026-02-14T01:25Z generation 1 turn 2 message\n  | line 1\n"));
        assert!(text.contains("  | line 12\n[cut: 3 more lines]\n2 "));
        for part in ["tool","completed","  | test","  | done","  | why","large: 5000000 bytes","6 unreadable\noutput stopped: source"] {
            assert!(text.contains(part),"{text}");
        }
        assert!(!text.contains("private") && !text.contains("line 13"));
    }
}
