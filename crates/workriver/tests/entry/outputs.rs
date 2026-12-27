//! What tasks and gates hand in: `output list` and `output show`, who reads them, and what a
//! blind worker is told.
use super::*;
use super::team::made;

/// Two gates that offer options and one that offers none, waiting, besides the entry's own.
fn with_gates() -> (Fx, Serve, String, Vec<TaskId>) {
    let mut gates = Vec::new();
    let (fx,s,user) = serve_fx(Fx::with(|w,t,_| {
        let options = ["now","later"].map(|o| workriver::work::GateOption { id:o.into(),label:format!("Do it {o}"),needs_note:false }).to_vec();
        for options in [options.clone(),options,vec![]] {
            gates.push(w.work().add_task(&t.tl,&t.intent,&NewTask { subkind:Some("decide".into()),options,..new_task(Kind::Gate,"when \"to\" do it") }).unwrap());
        }
        w.pass();
    }));
    (fx,s,user,gates)
}

#[test]
fn listed_and_shown() {
    let (fx,s,user,gates) = with_gates();
    let port = machine_port(&fx,&s);
    let lead = |args: &[&str], code| run(&mut agent(port,&fx.teamlead,args),code);
    let i = fx.team.intent.as_str();
    assert_eq!(lead(&["output","list",i],0),"");
    let dir = tempfile::tempdir().unwrap();
    let shot = dir.path().join("shot.png");
    std::fs::write(&shot,"a shot").unwrap();
    let t = made(&lead(&["task","add",i,"--kind","design","--title","sign \"in\"","--text","x"],0),"task ");
    lead(&["task","start",&t],0);
    let long = format!("first\n{}last","line\n".repeat(4000));
    let text = dir.path().join("design.md");
    std::fs::write(&text,&long).unwrap();
    lead(&["task","deliver",&t,"--file",text.to_str().unwrap(),"--attach",shot.to_str().unwrap()],0);
    let answers = [
        (&gates[0],json!({"result":"answered","option":"now","text":"but gently"}),"answered\nOption (the teamlead's words):\n  | Do it now\nThe user's words:\n  | but gently"),
        (&gates[1],json!({"result":"answered","option":"other","text":"never"}),"answered\nOption: Other, none of those offered\nThe user's words:\n  | never"),
        (&gates[2],json!({"result":"done"}),"done\nThe user wrote nothing with it."),
        (&fx.gate,json!({"result":"problem","text":"it is blank"}),"problem\nThe user's words:\n  | it is blank"),
    ];
    for (gate,body,_) in &answers {
        ok(post(s.port,&format!("/api/tasks/{gate}/answer"),&user,body));
        assert_eq!(ok(post(s.port,&format!("/api/tasks/{gate}/answer"),&user,body))["answer"]["progress"],"not_accepted");
    }
    let all = ok(get(s.port,&format!("/api/intents/{i}/outputs"),&user))["items"].as_array().unwrap().clone();
    let id = |n: usize| all[n]["id"].as_str().unwrap();
    assert_eq!(all.len(),5);
    let listed = lead(&["output","list",i],0);
    let lines: Vec<_> = listed.lines().collect();
    assert_eq!(lines[0],format!("d1 v1 \"sign \\\"in\\\"\" from task {t}: output {}",id(0)));
    assert_eq!(lines[1],format!("d2 v1 the user's answer to gate {} \"when \\\"to\\\" do it\": output {}",gates[0],id(1)));
    assert_eq!(lines.len(),5);
    assert_eq!(lead(&["output","list",i,"--task",gates[0].as_str()],0),format!("{}\n",lines[1]));

    let shown = lead(&["output","show",id(0)],0);
    assert!(shown.starts_with(&format!("{}\nFiles:\n  6 bytes image/png \"shot.png\"\n  | first\n",lines[0])),"{shown}");
    assert!(shown.ends_with("  | last\n") && shown.lines().count() == 4000+5,"whole");
    for (n,(gate,_,says)) in answers.iter().enumerate() {
        let shown = lead(&["output","show",id(n+1)],0);
        assert_eq!(shown,format!("{}\nThe user answered: {says}\n",lines[n+1]));
        assert!(!shown.contains("Next:"));
        assert!(lead(&["task","show",gate.as_str()],0).contains(&format!("\nOutput: d{} v1, workriver output show {}\n",n+2,id(n+1))));
    }
    // The page draws the ids in a text by their names; an agent reads the text alone.
    let list = made(&lead(&["task","add",i,"--kind","research","--title","index","--text","x"],0),"task ");
    lead(&["task","start",&list],0);
    lead(&["task","deliver",&list,"--text",&format!("see {t}")],0);
    let whole = |token: &str| ok(get(s.port,&format!("/api/outputs/{}",ok(get(s.port,&format!("/api/tasks/{list}"),&user))["task"]["output"]["id"].as_str().unwrap()),token));
    assert_eq!(whole(&user)["names"][&t]["title"],"sign \"in\"");
    for agent in [&fx.teamlead,&fx.worker,&fx.manager] {
        let o = whole(agent);
        assert_eq!((o["text"].as_str().unwrap(),o.get("names")),(format!("see {t}").as_str(),None));
    }
    // A message that is no output, and an id of nothing, are the same.
    let root = ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"]["thread_root"].as_str().unwrap().to_owned();
    for none in [root.as_str(),i] {
        assert_eq!(get(s.port,&format!("/api/outputs/{none}"),&user).status,404,"{none}");
    }
    // Records that do not agree are a fault, never an answer with a part left out.
    let db = workriver::store::rusqlite::Connection::open(fx.data.join("workriver.sqlite")).unwrap();
    let another = format!("task_id='{}'",TaskId::new());
    for (n,sql,back) in [(1,"option='gone'","option='now'"),(2,another.as_str(),"task_id=?1")] {
        let gate = gates[n-1].as_str();
        let set = |to: &str, of: &str| db.execute(&format!("UPDATE gate_answer SET {to} WHERE message_id=?2 AND ?1=?1"),[of,id(n)]).unwrap();
        assert_eq!((set(sql,gate),get(s.port,&format!("/api/outputs/{}",id(n)),&user).status),(1,500),"{sql}");
        set(back,gate);
    }
}

/// Each reader reads within the conversations it reads; a blind worker is refused every list, and
/// what its task was not given is not there for it, its own delivery and nothing at all alike.
#[test]
fn read_by_role() {
    let (fx,s,user) = served_up();
    let start = |t: &TaskId, by: &str| ok(post(s.port,&format!("/api/tasks/{t}/start"),by,&json!({})));
    let deliver = |t: &TaskId, by: &str, more: Value| {
        let mut body = json!({"note":"secret words"});
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ok(post(s.port,&format!("/api/tasks/{t}/deliver"),by,&body));
        ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"]["output"]["id"].as_str().unwrap().to_owned()
    };
    ok(post(s.port,&format!("/api/tasks/{}/start",fx.blind_task),&fx.blind,&json!({})));
    let own = deliver(&fx.blind_task,&fx.blind,json!({"reviewed_sha":sha("x")}));
    let t = made(&run(&mut agent(machine_port(&fx,&s),&fx.teamlead,&["task","add",fx.team.intent.as_str(),"--kind","implement","--title","hidden title","--text","x"]),0),"task ");
    let t = TaskId::parse(&t).unwrap();
    start(&t,&fx.teamlead);
    let id = deliver(&t,&fx.teamlead,json!({}));
    let (list,show) = (format!("/api/intents/{}/outputs",fx.team.intent),format!("/api/outputs/{id}"));
    for (who,token,status) in [("the user",&user,200),("its manager",&fx.manager,200),("its teamlead",&fx.teamlead,200),("a worker of it",&fx.worker,200),
        ("another intent's worker",&fx.other_worker,403),("another intent's teamlead",&fx.other_teamlead,403),] {
        assert_eq!([get(s.port,&list,token).status,get(s.port,&show,token).status],[status;2],"{who}");
    }
    assert_eq!(ok(get(s.port,&show,&fx.worker))["text"],"secret words");
    // Nothing of what there is: the refusals of what is there and of what is not are one.
    let nowhere = IntentId::new();
    let refused = |status: u16, path: String| { let r = get(s.port,&path,&fx.blind); assert_eq!(r.status,status,"{path}"); r.body };
    let lists = [list.clone(),format!("{list}?task={t}"),format!("{list}?task={nowhere}"),format!("/api/intents/{nowhere}/outputs")].map(|p| refused(403,p));
    let shows = [id.as_str(),own.as_str(),nowhere.as_str()].map(|o| refused(404,format!("/api/outputs/{o}")).replace(o,"ID"));
    assert!(lists.iter().all(|b| *b == lists[0]) && shows.iter().all(|b| *b == shows[0]),"{lists:?} {shows:?}");
    let its = ok(get(s.port,&format!("/api/tasks/{}",fx.blind_task),&fx.blind));
    assert!(its["task"].get("output").is_none(),"{its}");
}

/// What a task is given is named with it, read by its reader, and replaced by an edit; a blind
/// worker has the ids alone and, once it started, the words of those.
#[test]
fn what_a_task_is_given() {
    let (mut fx,s,user) = served_up();
    super::roles::resume(&mut fx,&s,&user,true);
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let lead = |args: &[&str], code| run(&mut agent(port,&fx.teamlead,args),code);
    let add = |more: &[&str]| made(&lead(&[&["task","add",i,"--title","build it","--text","x"],more].concat(),0),"task ");
    let dir = tempfile::tempdir().unwrap();
    let shot = dir.path().join("v7-shot.png");
    std::fs::write(&shot,"a shot").unwrap();
    let hand = |title: &str, text: &str| {
        let t = made(&lead(&["task","add",i,"--kind","design","--title",title,"--text","x"],0),"task ");
        lead(&["task","start",&t],0);
        lead(&["task","deliver",&t,"--text",text,"--attach",shot.to_str().unwrap()],0);
        let id = ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"]["output"]["id"].as_str().unwrap().to_owned();
        (t,id)
    };
    let ((t1,one),(t2,two)) = (hand("sign \"in\"","in the store"),hand("steps","two steps"));
    let shown = |t: &str| lead(&["task","show",t],0);
    let list = format!("\nEvery output of the intent: workriver output list {i}\n");
    let line = |what: &str, n: i64, title: &str, t: &str, id: &str| format!("\n{what}: d{n} v1 {title} from task {t}: output {id}");
    let (first,second) = (|what| line(what,1,"\"sign \\\"in\\\"\"",&t1,&one),|what| line(what,2,"\"steps\"",&t2,&two));

    let plain = add(&["--kind","implement"]);
    assert!(shown(&plain).contains("\nInput: the text alone\n") && shown(&plain).ends_with(&list),"{}",shown(&plain));
    let t = add(&["--kind","implement","--input",&two,"--input",&one]);
    assert!(shown(&t).contains(&format!("{}{}\n",first("Input"),second("Input"))) && !shown(&t).contains("text alone"),"{}",shown(&t));
    lead(&["task","edit",&t,"--title","again"],0);
    assert!(shown(&t).contains(&second("Input")));
    lead(&["task","edit",&t,"--input",&two],0);
    assert!(shown(&t).contains(&second("Input")) && !shown(&t).contains(&first("Input")));
    assert!(lead(&["task","edit",&t,"--no-input","--input",&two],2).contains("--no-input"));
    lead(&["task","edit",&t,"--no-input"],0);
    assert!(shown(&t).contains("\nInput: the text alone\n"));
    assert!(lead(&["task","edit",&t,"--input",&t1],1).contains(&format!("output {t1}")));
    assert!(lead(&["task","add",i,"--title","x","--text","y","--kind","design","--reviews",&one],1).contains("only a review reviews"));

    let review = add(&["--kind","review","--reviews",&one,"--input",&two]);
    assert!(shown(&review).contains(&format!("{}{}\n",first("Reviews"),second("Input"))),"{}",shown(&review));
    lead(&["task","edit",&review,"--no-input"],0);
    assert!(shown(&review).contains(&first("Reviews")) && !shown(&review).contains("\nInput: "),"{}",shown(&review));
    lead(&["task","start",&review],0);
    assert!(shown(&review).ends_with(&format!("\nDeliver: workriver task deliver {review} --file SUMMARY --findings FILE{list}")),"{}",shown(&review));
    lead(&["task","deliver",&review,"--text","it holds"],0);

    // A gate asks about what it is given, before it waits, while it does and once it is answered.
    // Held by a task not delivered yet: the daemon makes it wait as soon as it can.
    let before = add(&["--kind","research"]);
    let gate = add(&["--kind","gate","--gate","decide","--after",&before,"--input",&one]);
    let asks = |state: &str| { let text = shown(&gate); assert!(text.contains(&first("Input")) && !text.contains(&two) && text.contains(state),"{text}"); };
    asks(" todo ");
    lead(&["task","start",&before],0);
    lead(&["task","deliver",&before,"--text","looked"],0);
    task_until(&s,&user,&gate,"the gate waits",|t| t["state"]=="waiting");
    asks(" waiting ");
    assert!(lead(&["task","edit",&gate,"--input",&two],1).contains("not rewritten any more"));
    ok(post(s.port,&format!("/api/tasks/{gate}/answer"),&user,&json!({"result":"done"})));
    asks(" answered ");

    // The blind reviewer's task, which reviews code, given one of them and then the other.
    let b = fx.blind_task.as_str();
    let blind = |args: &[&str], code| run(&mut agent(port,&fx.blind,args),code);
    lead(&["task","edit",b,"--input",&one],0);
    lead(&["task","edit",b,"--input",&two],0);
    let db = workriver::store::rusqlite::Connection::open(fx.data.join("workriver.sqlite")).unwrap();
    db.execute("UPDATE task_output SET doc=2, version=2 WHERE message_id=?1",[&one]).unwrap();
    assert!(shown(b).contains(&format!("{} (v2 exists)\n",second("Input"))),"{}",shown(b));
    let page = ok(get(s.port,&format!("/api/tasks/{b}"),&user));
    assert_eq!((&page["task"]["given"][0]["output"]["id"],&page["task"]["given"][0]["newer"]["id"]),(&json!(two),&json!(one)));
    assert_eq!(ok(get(s.port,&format!("/api/tasks/{b}"),&fx.blind))["task"]["given"],json!([{"id":two,"used":"input"}]));
    blind(&["output","show",&two],1);
    // Two picks of the same words under other ids, which the teamlead made, and Other.
    let picked = |option: &str, pick: &str| {
        let t = add(&["--kind","gate","--gate","decide","--option",option,"--option","hold=Not yet"]);
        task_until(&s,&user,&t,"the gate waits",|t| t["state"]=="waiting");
        ok(post(s.port,&format!("/api/tasks/{t}/answer"),&user,&json!({"result":"answered","option":pick,"text":"today"})));
        ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"]["output"]["id"].as_str().unwrap().to_owned()
    };
    let answers = [picked("d3-v2=Take it","d3-v2"),picked("plain=Take it","plain"),picked("d3-v2=Take it","other")];
    lead(&["task","edit",b,"--input",&two,"--input",&answers[0],"--input",&answers[1],"--input",&answers[2]],0);
    blind(&["task","start",b],0);
    let raw = |id: &str| get(s.port,&format!("/api/outputs/{id}"),&fx.blind).body;
    assert_eq!(raw(&answers[0]),raw(&answers[1]),"the id of an option is not told");
    assert_eq!(serde_json::from_str::<Value>(&raw(&answers[0])).unwrap()["answer"],json!({"result":"answered","option":"Take it"}));
    assert_eq!(serde_json::from_str::<Value>(&raw(&answers[2])).unwrap()["answer"],json!({"result":"answered","picked":"other"}));
    assert_eq!(ok(get(s.port,&format!("/api/outputs/{}",answers[0]),&user))["answer"]["picked"],json!("d3-v2"));
    let seen = blind(&["task","show",b],0);
    assert!(seen.contains(&format!("\nDeliver: workriver task deliver {b} --file SUMMARY --reviewed SHA --findings FILE")),"{seen}");
    assert!(seen.contains(&format!("\nInput: output {two}\n")) && ["d2 v","v2","steps","output list",&one,&t2].iter().all(|w| !seen.contains(w)),"{seen}");
    assert_eq!(blind(&["output","show",&two],0),format!("output {two}\nFiles: 1, not given to you\n  | two steps\n"));
    for other in [&one,&t2] { assert!(blind(&["output","show",other],1).contains(&format!("output {other}"))); }
    let whole = ok(get(s.port,&format!("/api/outputs/{two}"),&fx.blind));
    assert_eq!(whole,json!({"text":"two steps","files":[],"withheld":1}));
}
