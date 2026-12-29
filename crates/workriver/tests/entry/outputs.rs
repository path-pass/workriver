//! What tasks and gates hand in: `output list` and `output show`, who reads them, and what a
//! blind worker is told.
use super::*;
use super::team::made;
use workriver::http::answer::TEXTS_TOO_LARGE;

/// Two gates that offer options and one that offers none, waiting, besides the entry's own.
fn with_gates() -> (Fx, Serve, String, Vec<TaskId>) {
    let mut gates = Vec::new();
    let (fx,s,user) = serve_fx(Fx::with(|w,t,_| {
        let options = ["now","later"].map(|o| workriver::work::GateOption { id:o.into(),label:format!("Do it {o}"),needs_note:false }).to_vec();
        for options in [options.clone(),options,vec![]] {
            gates.push(w.work().add_task(&t.tl, &t.intent, &NewTask { subkind:Some("decide".into()),options,..w.new_task(&t, Kind::Gate,"when \"to\" do it") }).unwrap());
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
    let t = made(&lead(&["task","add",i,"--line",fx.line.as_str(),"--kind","design","--title","sign \"in\"","--text","x"],0),"task ");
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
    let copy = kept_copy(&fx.data,&fx.agents[1],b"a shot","png");
    assert!(shown.starts_with(&format!("{}\n  | first\n",lines[0])),"{shown}");
    assert!(shown.ends_with(&format!("  | last\nFiles, your own copies:\n  1. 6 bytes image/png \"shot.png\"\n     {copy}\n     A picture: open this path with your own image tool, such as view_image.\n")),"{shown}");
    assert_eq!((shown.lines().count(),std::fs::read(&copy).unwrap().as_slice()),(4000+7,&b"a shot"[..]),"whole");
    for (n,(gate,_,says)) in answers.iter().enumerate() {
        let shown = lead(&["output","show",id(n+1)],0);
        assert_eq!(shown,format!("{}\nThe user answered: {says}\n",lines[n+1]));
        assert!(!shown.contains("Next:"));
        assert!(lead(&["task","show",gate.as_str()],0).contains(&format!("\nOutput: d{} v1, workriver output show {}\n",n+2,id(n+1))));
    }
    // The page draws the ids in a text by their names; an agent reads the text alone.
    let list = made(&lead(&["task","add",i,"--line",fx.line.as_str(),"--kind","research","--title","index","--text","x"],0),"task ");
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
    let t = made(&run(&mut agent(machine_port(&fx,&s),&fx.teamlead,&["task","add",fx.team.intent.as_str(),"--line",fx.line.as_str(),"--kind","implement","--title","hidden title","--text","x"]),0),"task ");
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
    let add = |more: &[&str]| made(&lead(&[&["task","add",i,"--line",fx.line.as_str(),"--title","build it","--text","x"],more].concat(),0),"task ");
    let dir = tempfile::tempdir().unwrap();
    let shot = dir.path().join("v7-shot.png");
    std::fs::write(&shot,"a shot").unwrap();
    let hand = |title: &str, text: &str| {
        let t = made(&lead(&["task","add",i,"--line",fx.line.as_str(),"--kind","design","--title",title,"--text","x"],0),"task ");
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
    assert!(lead(&["task","add",i,"--line",fx.line.as_str(),"--title","x","--text","y","--kind","design","--reviews",&one],1).contains("only a review reviews"));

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
    let copy = kept_copy(&fx.data,&fx.agents[3],b"a shot","png");
    assert_eq!(blind(&["output","show",&two],0),format!("output {two}\n  | two steps\nFiles, your own copies:\n  1. 6 bytes image/png \"attachment 1\"\n     {copy}\n     A picture: open this path with your own image tool, such as view_image.\n"));
    for other in [&one,&t2] { assert!(blind(&["output","show",other],1).contains(&format!("output {other}"))); }
    let whole = ok(get(s.port,&format!("/api/outputs/{two}"),&fx.blind));
    assert_eq!(whole,json!({"text":"two steps","files":[{"name":"attachment 1","mime":"image/png","size":6}]}));
    // Its file by the version alone, and only of a version it was given: every other is not there.
    let its = |id: &str, n: &str| { let a = get(port,&format!("/api/outputs/{id}/files/{n}"),&fx.blind); (a.status,a.body) };
    assert_eq!(its(&two,"1"),(200,json!({"path":copy}).to_string()));
    let nowhere = TaskId::new();
    let refused = [&one,&t2,nowhere.as_str()].map(|o| { let (status,body) = its(o,"1"); (status,body.replace(o,"ID")) });
    assert!(refused.iter().all(|r| r.0 == 404 && *r == refused[0]),"{refused:?}");
    for n in ["0","2","x","-1","99999999999999999999999"] { assert_eq!(its(&two,n).0,404,"{n}"); }
    for (_,body) in refused.iter().cloned().chain([its(&two,"2")]) { assert!(!body.contains("v7-shot") && !body.contains("attachment"),"{body}"); }
    let row = db.query_row("SELECT id FROM attachment WHERE owner_id=?1",[&two],|r| r.get::<_,String>(0)).unwrap();
    assert_eq!(get(s.port,&format!("/api/attachments/{row}"),&fx.blind).status,403,"R16 is as it was");
    // Taken from it, a copy it has does not answer.
    db.execute("DELETE FROM task_input WHERE task_id=?1 AND output_id=?2",[b,&two]).unwrap();
    assert!(blind(&["output","show",&two],1).contains(&format!("output {two}")));
    assert_eq!(its(&two,"1").0,404);
}

/// A design from its first version to the code, by the commands themselves: reviewed, changed,
/// asked about and given on. Each place says what it is to change or hands in, as a fact.
#[test]
fn a_design_is_changed_and_its_next_version_is_what_follows_names() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let lead = |args: &[&str], code| run(&mut agent(port,&fx.teamlead,args),code);
    let add = |more: &[&str]| lead(&[&["task","add",i,"--line",fx.line.as_str(),"--title","sign in","--text","x"],more].concat(),0);
    let shown = |t: &str| lead(&["task","show",t],0);
    let listed = |t: &str| lead(&["output","list",i,"--task",t],0);
    let ids = |t: &str| listed(t).lines().map(|l| l.rsplit(' ').next().unwrap().to_owned()).collect::<Vec<_>>();
    let none = "No document to change is named: what it delivers will be a new document.";
    let receipt = add(&["--kind","design"]);
    let t1 = made(&receipt,"task ");
    assert_eq!(receipt,format!("task {t1} todo\n{none}\n"));
    assert!(shown(&t1).contains(&format!("\n{none}\nInput: the text alone\n")));
    lead(&["task","start",&t1],0);
    assert!(shown(&t1).contains(&format!("\nDeliver: workriver task deliver {t1} --file SUMMARY\n")));
    lead(&["task","deliver",&t1,"--text","keep the token in a file"],0);
    assert!(!shown(&t1).contains(none),"said until it is delivered");
    let one = ids(&t1).remove(0);

    let review = made(&add(&["--kind","review","--reviews",&one]),"task ");
    lead(&["task","start",&review],0);
    lead(&["task","deliver",&review,"--text","not in a file"],0);

    let receipt = add(&["--kind","design","--revises",&one]);
    let t2 = made(&receipt,"task ");
    let will = format!("Will change d1 v1 ({one}).");
    assert_eq!(receipt,format!("task {t2} todo\n{will}\n"));
    let line = format!("d1 v1 \"sign in\" from task {t1}: output {one}");
    assert!(shown(&t2).contains(&format!("\n{will}\nInput: {line}\n")),"{}",shown(&t2));
    lead(&["task","edit",&t2,"--no-revises"],0);
    assert!(shown(&t2).contains(none));
    lead(&["task","edit",&t2,"--revises",&one],0);
    assert!(lead(&["task","edit",&t2,"--revises",&one,"--no-revises"],2).contains("--no-revises"));
    lead(&["task","start",&t2],0);
    assert!(shown(&t2).contains(&format!("\nDeliver: workriver task deliver {t2} --file DOCUMENT --of {one}\n")),"{}",shown(&t2));
    assert!(lead(&["task","deliver",&t2,"--text","x","--of",&ids(&review)[0]],1).contains("is not one the teamlead named"));
    lead(&["task","deliver",&t2,"--text","keep the token in the keychain","--of",&one],0);
    assert!(lead(&["task","deliver",&t2,"--text","again","--of",&one],1).contains("not doing"));
    assert_eq!(ids(&t2).len(),1,"the delivery made again made no version");
    let two = ids(&t2).remove(0);
    assert_eq!(listed(&t2),format!("d1 v2 \"sign in\" from task {t2}, based on d1 v1: output {two}\n"));
    assert!(lead(&["output","show",&two],0).starts_with(&listed(&t2)));
    assert!(shown(&t2).contains(&format!("\nOutput: d1 v2, based on d1 v1, workriver output show {two}\n")));
    assert!(shown(&review).contains(&format!("\nReviews: {line} (v2 exists)\n")));

    let receipt = add(&["--kind","gate","--gate","decide","--input",&two]);
    let gate = made(&receipt,"task ");
    assert_eq!(receipt,format!("task {gate} todo\n"));
    task_until(&s,&user,&gate,"the gate waits",|t| t["state"]=="waiting");
    let page = ok(post(s.port,&format!("/api/tasks/{gate}/answer"),&user,&json!({"result":"done"})));
    assert_eq!(page["answer"]["result"],"done","{page}");
    let answer = ids(&gate).remove(0);
    let build = made(&add(&["--kind","implement","--after",&gate,"--input",&two,"--input",&answer]),"task ");
    assert!(shown(&build).contains(&format!("\nInput: {}",listed(&t2))) && !shown(&build).contains("exists"),"{}",shown(&build));
    let given = &ok(get(s.port,&format!("/api/tasks/{build}"),&user))["task"]["given"][0];
    assert_eq!((&given["output"]["base"],given.get("newer")),(&json!({"id":one,"version":1,"title":"sign in"}),None));
}

/// Several documents by one command: numbered in the list's order, each with its own files.
#[test]
fn several_documents_by_one_command() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let lead = |args: &[&str], code| run(&mut agent(port,&fx.teamlead,args),code);
    let task = |more: &[&str]| { let t = made(&lead(&[&["task","add",i,"--line",fx.line.as_str(),"--kind","design","--title","sign in","--text","x"],more].concat(),0),"task "); lead(&["task","start",&t],0); t };
    let handed = |t: &str| ok(get(s.port,&format!("/api/intents/{i}/outputs?task={t}"),&user))["items"].as_array().unwrap().clone();
    let hand = |text: &str| { let t = task(&[]); lead(&["task","deliver",&t,"--text",text],0); handed(&t)[0]["id"].as_str().unwrap().to_owned() };
    let (one,two) = (hand("one"),hand("two"));
    let t = task(&["--revises",&one,"--revises",&two]);
    assert!(lead(&["task","show",&t],0).contains(&format!("\nWill change d1 v1 ({one}), d2 v1 ({two}).\n")));
    assert!(lead(&["task","show",&t],0).contains(&format!("\nDeliver: workriver task deliver {t} --outputs LIST\nLIST is a JSON file; its form: workriver task deliver --help\n")));

    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str, text: &str| { let p = dir.path().join(name); std::fs::write(&p,text).unwrap(); p.to_str().unwrap().to_owned() };
    let long = "l\n".repeat(20);
    let (a,b,shot,list) = (path("a.md","the steps"),path("b.md",&long),path("shot.png","a shot"),dir.path().join("list.json"));
    let list = list.to_str().unwrap();
    let deliver = |all: Value, more: &[&str], code| { std::fs::write(list,all.to_string()).unwrap(); lead(&[&["task","deliver",&t,"--outputs",list],more].concat(),code) };
    for (all,says) in [
        (json!([]),"names at least one text"),
        (json!({"file":a}),"--outputs is a JSON list"),
        (json!([{"file":a,"new":"x"},{"file":a}]),"output 2 of the list: it says of"),
        (json!([{"file":a,"new":"x","of":one}]),"output 1 of the list: it says of"),
        (json!([{"file":a,"new":"x","title":"y"}]),"the title of a new document is what new says"),
        (json!([{"file":a,"new":"x","as":"y"}]),"output 1 of the list: unknown field"),
        (json!([{"file":"-","new":"x"},{"file":"-","new":"y"}]),"use standard input only once"),
        (json!([{"file":a,"new":"x"},{"file":dir.path().join("none"),"new":"x"}]),"output 2 of the list: cannot read"),
    ] {
        let said = deliver(all,&[],2);
        assert!(said.contains(says),"{said}");
    }
    for (more,says) in [(["--of",&one],"--of"),(["--title","x"],"--title"),(["--attach",&shot],"--attach"),(["--text","x"],"--text")] {
        assert!(deliver(json!([{"file":a,"new":"x"}]),&more,2).contains(says),"{says}");
    }
    let big = path("big.md",&"x".repeat(600 << 10));
    // Read no further than the one that passes what a command carries: the third is not there.
    let none = dir.path().join("none");
    let past = |n: usize| format!("output {n} of the list: {TEXTS_TOO_LARGE}\n");
    assert_eq!(deliver(json!([{"file":big,"new":"x"},{"file":big,"new":"y"},{"file":none,"new":"z"}]),&[],2),past(2),"all of one command together");
    let alone = path("alone.md",&"x".repeat((1 << 20)+1));
    assert_eq!(deliver(json!([{"file":alone,"new":"x"},{"file":none,"new":"z"}]),&[],2),past(1));
    // Within it as read, past it as sent.
    let quoted = path("quoted.md",&"\"".repeat(600 << 10));
    assert_eq!(deliver(json!([{"file":quoted,"new":"x"}]),&[],2),format!("{TEXTS_TOO_LARGE}\n"));
    assert!(TEXTS_TOO_LARGE.contains("--attach") && TEXTS_TOO_LARGE.contains("attachments"),"how a list names a file too");
    // One key twice in an entry says two things: neither is taken.
    for (twice,entry) in [("file",format!(r#"{{"file":"{a}","file":"{b}","of":"{one}"}}"#)),("of",format!(r#"{{"file":"{a}","of":"{one}","of":"{two}"}}"#))] {
        std::fs::write(list,format!(r#"[{{"file":"{a}","new":"x"}},{entry}]"#)).unwrap();
        let said = lead(&["task","deliver",&t,"--outputs",list],2);
        assert!(said.contains(&format!("output 2 of the list: duplicate field `{twice}`")),"{said}");
    }
    assert!(handed(&t).is_empty());
    let both = json!([{"file":a,"new":"Steps","attachments":[shot]},{"file":b,"of":two,"title":"sign in again","attachments":[b,shot]}]);
    // By the line `task show` gives, as a shell reads it, its placeholder alone replaced.
    let shown = lead(&["task","show",&t],0);
    let line = shown.lines().find_map(|l| l.strip_prefix("Deliver: workriver ")).unwrap().replace("LIST",list);
    std::fs::write(list,both.to_string()).unwrap();
    let as_lead = agent(port,&fx.teamlead,&[]);
    let mut sh = Command::new("/bin/sh");
    sh.env_clear().envs(as_lead.get_envs().filter_map(|(k,v)| Some((k,v?)))).args(["-c",&format!("'{}' {line}",env!("CARGO_BIN_EXE_workriver"))]);
    run(&mut sh,0);
    let got = handed(&t);
    // The same delivery again is refused and makes no other version of anything.
    assert!(deliver(both,&[],1).contains("not doing"));
    assert_eq!(handed(&t),got);
    let (second,first) = (got[0]["id"].as_str().unwrap(),got[1]["id"].as_str().unwrap());
    assert_eq!(got.iter().map(|o| (o["doc"].as_i64().unwrap(),o["version"].as_i64().unwrap(),o["title"].as_str().unwrap())).collect::<Vec<_>>(),[(2,2,"sign in again"),(3,1,"Steps")]);
    let row = task_row(&s,&user,&t);
    assert_eq!((&row["output"]["id"],&row["delivery_note"],row["delivery_files"].as_array().unwrap().len()),(&json!(first),&json!("the steps"),1));
    assert_eq!((row["more"].as_array().unwrap().len(),&row["more"][0]["long"],row["more"][0]["files"].as_array().unwrap().len()),(1,&json!(true),2));
    let shown = lead(&["task","show",&t],0);
    assert!(shown.contains(&format!("\nOutput: d3 v1, workriver output show {first}\n")),"{shown}");
    assert!(shown.contains(&format!("\nOutput: d2 v2, based on d2 v1, workriver output show {second}\n  | l\n")) && shown.contains(&format!("[cut: workriver output show {second}]\nFiles:\n")),"{shown}");
    assert!(lead(&["output","show",second],0).contains("\"b.md\"\n"));
}

/// Where the machine whose data is `data` keeps the copy of `bytes` that is `agent`'s own.
pub(super) fn kept_copy(data: &Path, agent: &impl ToString, bytes: &[u8], ends: &str) -> String {
    use sha2::Digest;
    let sha: String = sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    data.canonicalize().unwrap().join("agents").join(agent.to_string()).join("files").join(format!("{sha}.{ends}")).to_str().unwrap().to_owned()
}

/// The user's pictures with an answer, several at once, each reader its own copies; one that
/// cannot be fetched is said last, and the same command fetches it once it can.
#[test]
fn files_are_opened_as_copies_of_ones_own() {
    let (mut fx,s,user) = served_up();
    super::roles::resume(&mut fx,&s,&user,false);
    let port = machine_port(&fx,&s);
    let files: [(&str,&[u8]);3] = [("../a b.PNG",b"one"),("notes.md",b"two"),("none",b"three")];
    ok(answer_with_files(s.port,&user,fx.gate.as_str(),&json!({"result":"problem","text":"look"}),&files));
    let id = ok(get(s.port,&format!("/api/tasks/{}",fx.gate),&user))["task"]["output"]["id"].as_str().unwrap().to_owned();
    let of = |agent: &AgentId| [("one","png"),("two","md"),("three","bin")].map(|(b,e)| kept_copy(&fx.data,agent,b.as_bytes(),e));
    let (lead,worker) = (of(&fx.agents[1]),of(&fx.agents[2]));
    for (token,paths) in [(&fx.teamlead,&lead),(&fx.worker,&worker)] {
        let shown = run(&mut agent(port,token,&["output","show",&id]),0);
        assert!(shown.contains("\n  | look\nFiles, your own copies:\n  1. "),"{shown}");
        assert_eq!(shown.matches("A picture:").count(),1);
        for (path,(_,bytes)) in paths.iter().zip(files) { assert!(shown.contains(&format!("\n     {path}\n"))); assert_eq!(std::fs::read(path).unwrap(),bytes); }
    }
    // One's own copy changed is another's and the user's no less; its next reading is whole again.
    std::fs::write(&lead[0],"ONE").unwrap();
    let show = || agent(port,&fx.teamlead,&["output","show",&id]);
    run(&mut agent(port,&fx.worker,&["output","show",&id]),0);
    assert_eq!(std::fs::read(&worker[0]).unwrap(),b"one");
    run(&mut show(),0);
    assert_eq!(std::fs::read(&lead[0]).unwrap(),b"one");
    // In the way of the second: the rest first, then what failed and why, and a failure's exit.
    std::fs::remove_file(&lead[1]).unwrap();
    std::fs::create_dir(&lead[1]).unwrap();
    let out = show().output().unwrap();
    let (text,error) = (String::from_utf8(out.stdout).unwrap(),String::from_utf8(out.stderr).unwrap());
    assert_eq!(out.status.code(),Some(5));
    assert!(text.contains("  | look\n") && text.contains(&lead[0]) && text.contains(&lead[2]) && !text.contains(&lead[1]),"{text}");
    assert!(error.starts_with("Files not fetched; run the same command to try again:\n  2. 3 bytes text/markdown \"notes.md\": this machine cannot keep the file: ") && error.lines().count() == 2,"{error}");
    std::fs::remove_dir(&lead[1]).unwrap();
    assert!(run(&mut show(),0).contains(&lead[1]));
    // Another intent's agent, though it knows the id; and the page's listener has no such route.
    let path = format!("/api/outputs/{id}/files/1");
    assert_eq!(get(port,&path,&fx.other_teamlead).status,403);
    assert_eq!(get(port,&path,&user).status,401);
    assert!(!get(s.port,&path,&fx.teamlead).body.contains("one"));
}

/// The words and each copy are printed as they come, not once the last file has: a command
/// ended while it waits has shown what it had.
#[test]
fn what_has_come_is_printed_before_the_next_file() {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind(("127.0.0.1",0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("copy.md");
    std::fs::write(&copy,"x").unwrap();
    let id = TaskId::new();
    let token = workriver::access::Secret::sample();
    let mut child = agent(port,token.expose(),&["output","show",id.as_str()]).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let (tx,lines) = std::sync::mpsc::channel();
    let out = child.stdout.take().unwrap();
    std::thread::spawn(move || for l in BufReader::new(out).lines() { if tx.send(l.unwrap()).is_err() { break } });
    let answer = |body: Value| {
        let mut s = listener.accept().unwrap().0;
        let mut asked = Vec::new();
        while !asked.ends_with(b"\r\n\r\n") { let mut b = [0]; s.read_exact(&mut b).unwrap(); asked.push(b[0]); }
        let body = body.to_string();
        write!(s,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    };
    let next = || lines.recv_timeout(Duration::from_secs(10)).expect("printed before the next file is answered");
    let file = json!({"name":"a.md","mime":"text/markdown","size":1});
    answer(json!({"text":"the words","files":[file,file]}));
    assert_eq!([next(),next()],[format!("output {id}"),"  | the words".into()]);
    for n in 1..=2 {
        answer(json!({"path":copy}));
        if n == 1 { assert_eq!(next(),"Files, your own copies:"); }
        assert_eq!([next(),next()],[format!("  {n}. 1 bytes text/markdown \"a.md\""),format!("     {}",copy.display())]);
    }
    assert!(child.wait().unwrap().success() && lines.recv().is_err());
}
