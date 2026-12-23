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
    let review = made(&lead(&["task","add",i,"--kind","review","--title","check","--reviews",fx.implement.as_str(),"--text","read"]),"task ");
    lead(&["task","start",&review]);
    lead(&["task","deliver",&review,"--text","found","--reviewed",&sha("abc"),"--finding","P1 one","--finding","P2 two","--finding","P3 three"]);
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
    let fix = made(&lead(&["task","add",i,"--kind","implement","--cause",accepted,"--title","repair","--text","change"]),"task ");
    assert_eq!(task_row(&s,&user,&fix)["cause"],accepted);
    assert!(lead(&["task","show",&review]).contains(&format!("fix task {fix}")));
    lead(&["task","drop",&fix]);

    let q = fx.requests[0].as_str();
    let withdraw = ["merge","withdraw",q];
    refused(&withdraw);
    assert_eq!(lead(&withdraw),format!("merge request {q} withdrawn\n"));
    let candidate = sha("candidate");
    let actual = sha("actual");
    let request = ["merge","request",fx.line.as_str(),"--branch","feat/a","--sha",&candidate];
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
    for t in [&fx.implement,&fx.blind_task,&fx.gate] { lead(&["task","drop",t.as_str()]); }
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
    use workriver::{agents, inputs};
    // A denial has a retry option but holds no turn. Seed its pending state
    // directly, so this assertion never races an expiry timer.
    let (fx,s,_) = serve_fx(Fx::with(|w,_,worker| {
        let a = &worker.0.id;
        let request = inputs::Request {
            request: 1, turn: 1, source: None, kind: "denied".into(), summary: "retry".into(),
            cwd: None, why: None, why_kind: None,
            offer: inputs::Offer::Options(vec![inputs::Choice { id: "approve_retry".into(), label: None }]),
        };
        let g = w.n.row_of(a).generation;
        w.n.b.write(|u| inputs::raise(w.n.b,u,a,g,request.clone(),|u,id,text|
            agents::card(w.n.b,w.n.chat,u,a,id,text))).unwrap();
    }));
    let port = machine_port(&fx,&s);
    let call = |args: &[&str],exit| run(&mut agent(port,&fx.teamlead,args),exit);
    for t in [&fx.implement,&fx.blind_task,&fx.gate] { call(&["task","drop",t.as_str()],0); }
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
    let gate = made(&call(&["task","add",i,"--kind","gate","--title","try","--text","check"]),"task ");
    task_until(&s,&user,&gate,"gate open",|t|t["state"]=="waiting");
    for (t,body) in [(fx.gate.as_str(),json!({"result":"pass"})),(&gate,json!({"result":"fail","text":"no"}))] {
        let path = format!("/api/tasks/{t}/answer");
        run(&mut agent(port,&fx.teamlead,&["task","answer",t,"pass"]),2);
        assert_eq!(post(s.port,&path,&fx.teamlead,&body).status,403);
        assert_eq!(task_row(&s,&user,t)["state"],"waiting");
        let answer = ok(post(s.port,&path,&user,&body));
        let show = call(&["task","show",t]);
        assert!(show.contains(&format!("task {t} answered {}",body["result"].as_str().unwrap())));
        assert!(!show.contains(answer["answer"]["id"].as_str().unwrap()));
    }
    assert_eq!(call(&["task","list",i,"--state","answered"]).lines().count(),2);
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
