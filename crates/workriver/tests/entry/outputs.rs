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

/// Each reader reads within the conversations it reads; a blind worker reads neither, and is told
/// the same of what is there, of its own delivery and of nothing.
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
        ("another intent's worker",&fx.other_worker,403),("another intent's teamlead",&fx.other_teamlead,403),("a blind worker",&fx.blind,403)] {
        assert_eq!([get(s.port,&list,token).status,get(s.port,&show,token).status],[status;2],"{who}");
    }
    assert_eq!(ok(get(s.port,&show,&fx.worker))["text"],"secret words");
    // Nothing of what there is: the refusals of what is there and of what is not are one.
    let nowhere = IntentId::new();
    let refused = |path: String| { let r = get(s.port,&path,&fx.blind); assert_eq!(r.status,403,"{path}"); r.body };
    let lists = [list.clone(),format!("{list}?task={t}"),format!("{list}?task={nowhere}"),format!("/api/intents/{nowhere}/outputs")].map(refused);
    let shows = [show.clone(),format!("/api/outputs/{own}"),format!("/api/outputs/{nowhere}")].map(refused);
    assert!(lists.iter().all(|b| *b == lists[0]) && shows.iter().all(|b| *b == shows[0]),"{lists:?} {shows:?}");
    let its = ok(get(s.port,&format!("/api/tasks/{}",fx.blind_task),&fx.blind));
    assert!(its["task"].get("output").is_none(),"{its}");
}
