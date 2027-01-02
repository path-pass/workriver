//! Decisions, merge results and the handoff that ends a team.
use super::*;
use super::team::made;

#[test]
fn review_to_finish() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let lead = |args: &[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let refused = |args: &[&str]| assert!(run(&mut agent(port,&fx.manager,args),1).starts_with("refused: "));
    let review = made(&lead(&["task","add",i,"--line",fx.line.as_str(),"--kind","review","--title","check","--reviews",fx.implement.as_str(),"--text","read"]),"task ");
    lead(&["task","start",&review]);
    lead(&["task","deliver",&review,"--text","found","--reviewed",&sha("abc"),"--findings",&findings_file(&fx,&[("P1","one"),("P2","two"),("P3","three")])]);
    let findings = task_row(&s,&user,&review)["findings"].take();
    let mut accepted = "";
    for (n,(decision,state)) in [("accept","accepted"),("reject","rejected"),("defer","deferred")].into_iter().enumerate() {
        let f = findings[n]["id"].as_str().unwrap();
        let args = ["finding","decide",f,decision,"--text","because"];
        refused(&args);
        assert_eq!(lead(&args),format!("finding {f} {state}\n"));
        let row = task_row(&s,&user,&review);
        assert_eq!(row["findings"][n]["state"],state);
        assert_eq!(row["findings"][n]["decided_note"],"because");
        if decision=="accept" { accepted = f; }
    }
    let fix = made(&lead(&["task","add",i,"--line",fx.line.as_str(),"--kind","implement","--cause",accepted,"--title","repair","--text","change"]),"task ");
    assert_eq!(task_row(&s,&user,&fix)["causes"],serde_json::json!([accepted]));
    assert!(lead(&["task","show",&review]).contains(&format!(" leads to task {fix}")));
    lead(&["task","drop",&fix,"--text","x"]);

    let q = fx.requests[0].as_str();
    let withdraw = ["merge","withdraw",q];
    refused(&withdraw);
    assert_eq!(lead(&withdraw),format!("merge request {q} withdrawn\n"));
    let candidate = sha("candidate");
    let actual = sha("actual");
    let request = ["merge","request",fx.line.as_str(),"--branch","feat/x","--sha",&candidate];
    refused(&request);
    let ask = || {
        let receipt = lead(&request);
        let id = made(&receipt,"merge request ");
        assert_eq!(receipt,format!("merge request {id} requested\n"));
        id
    };
    let failed = ask();
    let fail = ["merge","failed",&failed,"--text","push failed"];
    refused(&fail);
    assert_eq!(lead(&fail),format!("merge request {failed} failed\n"));
    let ok_id = ask();
    let done = ["merge","done",&ok_id,"--sha",&actual,"--how","merge_commit"];
    refused(&done);
    assert_eq!(lead(&done),format!("merge request {ok_id} merged \"{actual}\"\n"));
    let text = lead(&["intent","show",i]);
    let line = |id: &str| text.lines().find(|l|l.starts_with(id)).unwrap();
    let withdrawn = line(q).contains("withdrawn") && !line(q).contains("merged");
    let merged = line(&ok_id).contains(&format!("sha \"{candidate}\"")) && line(&ok_id).contains(&format!("merged \"{actual}\" merge_commit"));
    assert_eq!((withdrawn,merged),(true,true),"{}\n{}",line(q),line(&ok_id));
    assert!(line(&failed).contains("failed \"push failed\""));
    let rows = ok(get(s.port,&format!("/api/intents/{i}"),&user));
    let result = |id: &str| rows["merge_requests"].as_array().unwrap().iter().find(|r|r["id"]==id).unwrap()["result"].clone();
    assert!(result(q).is_null());
    assert_eq!(result(&failed)["outcome"]["failed"]["note"],"push failed");
    assert_eq!(result(&ok_id)["request_sha"],candidate);
    assert_eq!(result(&ok_id)["outcome"]["merged"]["sha"],actual);

    let finish = ["team","finish",i,"--text","handover"];
    refused(&finish);
    assert!(run(&mut agent(port,&fx.teamlead,&finish),1).contains("task"));
    for t in [&fx.implement,&fx.blind_task,&fx.gate] { lead(&["task","drop",t.as_str(),"--text","x"]); }
    for a in [&fx.worker_id,&fx.agents[3]] {
        let id = a.as_str();
        let first = fx.w.n.row_of(a).generation;
        lead(&["agent","resume",id]);
        settled(&s,&user,a,first);
        lead(&["agent","close",id,"--generation",&(first+1).to_string()]);
        super::plan::wait_state(&s,&user,id,"closed");
    }
    let handoff = made(&lead(&finish),&format!("team of intent {i} finished; handoff "));
    let team = ok(get(s.port,&format!("/api/intents/{i}"),&fx.manager));
    assert_eq!(team["team"]["handoff"],handoff);
    assert_eq!(ok(get(s.port,&format!("/api/messages/{handoff}"),&user))["message"]["text"],"handover");
}

#[test]
fn pending_approval() {
    let (fx,s,_) = serve_fx(Fx::with(|w,_,worker| pending_denial(w, &worker.0.id)));
    let port = machine_port(&fx,&s);
    let call = |args: &[&str],exit| run(&mut agent(port,&fx.teamlead,args),exit);
    for t in [&fx.implement,&fx.blind_task,&fx.gate] { call(&["task","drop",t.as_str(),"--text","x"],0); }
    let error = call(&["team","finish",fx.team.intent.as_str(),"--text","handoff"],1);
    assert!(error.contains("approval") && error.contains("pending"),"{error}");
    assert!(error.contains("awaits the user's answer"),"{error}");
}

#[test]
fn gate_results() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let call = |args: &[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let gate = made(&call(&["task","add",i,"--line",fx.line.as_str(),"--kind","gate","--gate","test","--title","try","--text","check"]),"task ");
    task_until(&s,&user,&gate,"gate open",|t|t["state"]=="waiting");
    for (t,body) in [(fx.gate.as_str(),json!({"result":"done"})),(&gate,json!({"result":"problem","text":"no"}))] {
        let path = format!("/api/tasks/{t}/answer");
        run(&mut agent(port,&fx.teamlead,&["task","answer",t,"done"]),2);
        assert_eq!(post(s.port,&path,&fx.teamlead,&body).status,403);
        assert_eq!(task_row(&s,&user,t)["state"],"waiting");
        let answer = ok(post(s.port,&path,&user,&body));
        let show = call(&["task","show",t]);
        assert!(show.contains(&format!("task {t} answered {}",body["result"].as_str().unwrap())));
        assert!(!show.contains(answer["answer"]["id"].as_str().unwrap()));
    }
    assert_eq!(call(&["task","list",i,"--state","answered"]).lines().count(),2);
}

/// A worker that is stuck puts a gate before its task, from its shell: both tasks say so, the user's
/// answer is given to the worker, and the teamlead reads it.
#[test]
fn a_gate_before_a_task() {
    let (mut fx,s,user) = served_up();
    super::roles::resume(&mut fx,&s,&user,false);
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let lead = |args: &[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let task = made(&lead(&["task","add",i,"--line",fx.line.as_str(),"--kind","implement","--title","publish","--text","do it"]),"task ");
    lead(&["task","assign",&task,fx.worker_id.as_str()]);
    let call = |args: &[&str],exit| run(&mut agent(port,&fx.worker,args),exit);
    call(&["task","start",&task],0);
    let add = ["task","add",i,"--kind","gate","--gate","test","--title","sign in","--text","Sign in to the registry.","--blocks",&task];
    for more in [["--after",&task],["--line",fx.line.as_str()],["--revises",&task],["--cause",&task],["--reviews",&task],["--input",&task]] {
        assert!(call(&[&add[..],&more[..]].concat(),2).contains("cannot be used with"));
    }
    let gate = made(&call(&add,0),"task ");
    task_until(&s,&user,&gate,"gate open",|t|t["state"]=="waiting");
    for show in [call(&["task","show",&task],0),lead(&["task","show",&task])] {
        assert!(show.contains(&format!("\nWaits for the user: gate {gate}")),"{show}");
    }
    assert!(lead(&["task","show",&gate]).contains(&format!("\nPut before task {task}")));
    ok(post(s.port,&format!("/api/tasks/{gate}/answer"),&user,&json!({"result":"done","text":"signed in"})));
    assert!(!call(&["task","show",&task],0).contains("Waits for the user"));
    assert!(lead(&["task","show",&gate]).contains(&format!("task {gate} answered done")));

    let choice = ["task","add",i,"--kind","gate","--gate","decide","--title","when","--text","Which release?","--blocks",&task,
        "--option","now=This release","--option","later=Next release","--require-note","later"];
    let question = made(&call(&choice,0),"task ");
    task_until(&s,&user,&question,"question open",|t|t["state"]=="waiting");
    let show = lead(&["task","show",&question]);
    assert!(show.contains("later \"Next release\" (a note required)"),"{show}");
    ok(post(s.port,&format!("/api/tasks/{question}/answer"),&user,&json!({"result":"answered","option":"later","text":"after testing"})));
    let output = task_row(&s,&user,&question)["output"]["id"].as_str().unwrap().to_owned();
    let shown = call(&["output","show",&output],0);
    assert!(shown.contains("Option (an agent's words):\n  | Next release\nThe user's words:\n  | after testing"),"{shown}");

    // The teamlead's own drop of the task names the gate that is left; the worker drops its gate.
    let left = made(&call(&add,0),"task ");
    let dropped = lead(&["task","drop",&task,"--reason","not now"]);
    assert!(dropped.contains(&format!("\nGate {left}, put before it, still asks the user.")),"{dropped}");
    assert_eq!(call(&["task","drop",&left,"--reason","not needed"],0).trim(),format!("task {left} dropped"));
}

#[test]
fn a_commit_with_a_newline_is_refused_in_one_line() {
    let (fx,s,_) = served_up();
    let port = machine_port(&fx,&s);
    let q = fx.requests[0].as_str();
    let text = run(&mut agent(port,&fx.teamlead,&["merge","done",q,"--sha","head\nsecond","--how","other"]),1);
    assert_eq!(text.lines().count(),1);
    assert!(text.starts_with("refused: ") && text.contains("resulting commit") && text.contains("40 or 64 lowercase hex digits"),"{text}");
}
