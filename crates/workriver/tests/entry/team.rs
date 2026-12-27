//! Team commands through the machine service with a real launch credential.
use super::*;
use workriver::http::answer::TEXTS_TOO_LARGE;

#[test]
fn list_lines() {
    let (fx,s,_) = serve_fx(Fx::with(|w,team,_| {
        for n in 0..57 {
            let title = format!("task {n}\n\"{}", "汉字\\\"".repeat(280));
            w.work().add_task(&team.tl, &team.intent, &new_task(Kind::Research,&title)).unwrap();
        }
    }));
    let i = fx.team.intent.as_str();
    let rows = ok(get(s.port,&format!("/api/intents/{i}/tasks"),&fx.manager));
    let rows = rows["items"].as_array().unwrap();
    assert_eq!(rows.len(),60);
    let text = run(&mut agent(machine_port(&fx,&s),&fx.manager,&["task","list",i]),0);
    assert_eq!(text.lines().count(),60);
    for (line,row) in text.lines().zip(rows) {
        assert!(line.len() <= 2048, "{} bytes",line.len());
        assert_eq!(line.split_whitespace().nth(1),row["id"].as_str());
        if row["kind"] == "research" {
            assert!(line[line.find('"').unwrap()..].len() <= 256);
            assert!(line.contains("\\\"汉字") && line.contains("[cut]"));
        } else { assert!(!line.contains("[cut]")); }
    }
}

pub(super) fn made(line: &str, kind: &str) -> String {
    let id = line.strip_prefix(kind).unwrap().split_whitespace().next().unwrap();
    workriver::ids::canonical_id("record",id).unwrap().to_owned()
}

/// The files of a check, a delivery and a finding from the command line, through the machine:
/// `task show` says each one's size, type and quoted name, and nothing of what is in it.
#[test]
fn task_files() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let lead = |args: &[&str], code| run(&mut agent(port,&fx.teamlead,args),code);
    let i = fx.team.intent.as_str();
    let t = made(&lead(&["task","add",i,"--kind","tests","--title","try it","--text","all of it"],0),"task ");
    lead(&["task","start",&t],0);
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| { let p = dir.path().join(name); std::fs::write(&p,format!("in {name}")).unwrap(); p.to_str().unwrap().to_owned() };
    let (shot,log,odd) = (file("shot.png"),file("run.log"),file("it's odd.txt"));
    lead(&["task","evidence",&t,"--command","npm test","--result","1 failed","--failed","--attach",&log],0);
    let list = file("findings.json");
    std::fs::write(&list,json!([
        {"severity":"P1","problem":"it breaks","impact":"no entry","where":["a.rs:3","b.rs"],"suggestion":{"decision":"defer","reason":"rare"},"external":{"system":"jira","key":"ABC-12"}},
        {"severity":"P2","problem":"it is slow","impact":"a wait","where":["c.rs"],"attachments":[odd,log]}]).to_string()).unwrap();
    lead(&["task","deliver",&t,"--text","tried","--findings",&list,"--attach",&shot],0);
    let row = ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"].take();
    let names = |v: &Value| v.as_array().map(|a| a.iter().map(|f| f["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(names(&row["delivery_files"]),["shot.png"]);
    assert_eq!([names(&row["findings"][0]["files"]),names(&row["findings"][1]["files"])],[vec![],vec!["it's odd.txt".to_owned(),"run.log".into()]]);
    let show = lead(&["task","show",&t,"--full"],0);
    for part in ["  | tried\nFiles:\n  11 bytes image/png \"shot.png\"\n","  | 1 failed\nFiles:\n  10 bytes text/plain \"run.log\"\n",
        " \"jira:ABC-12\"\n  | it breaks\nIf left:\n  | no entry\nWhere:\n  | a.rs:3\n  | b.rs\nSuggests defer:\n  | rare\n",
        "  | it is slow\nIf left:\n  | a wait\nWhere:\n  | c.rs\nFiles:\n  15 bytes text/plain \"it's odd.txt\"\n  10 bytes text/plain \"run.log\""] {
        assert!(show.contains(part),"{part}\n--\n{show}");
    }
    assert!(!show.contains("in run.log"));
    // Added to afterwards, each with its files, and read where the finding is and by who fixes it.
    let f = row["findings"][1]["id"].as_str().unwrap();
    let on_task = made(&lead(&["task","note",&t,"--text","see the shot","--attach",&shot],0),&format!("task {t} note "));
    let added = made(&lead(&["finding","note",f,"--text","slower yet","--attach",&log],0),&format!("finding {f} note "));
    // A file alone says it, on either; neither a text nor a file is no note.
    for (of,id,what) in [("task",t.as_str(),"a requirement"),("finding",f,"a note")] {
        made(&lead(&[of,"note",id,"--attach",&shot],0),&format!("{of} {id} note "));
        for none in [&[][..],&["--text",""],&["--text"," "],&["--text","\u{200b}"]] {
            assert_eq!(lead(&[&[of,"note",id],none].concat(),1),format!("refused: {what} needs its text: --text \"...\" (or a file: --attach FILE)\n"),"{none:?}");
        }
        assert!(lead(&[of,"note",id,"--text","a","--file","b"],2).contains("cannot be used with"));
    }
    let refused = lead(&["finding","decide",f,"revise"],1);
    assert!(refused.contains("revise needs a note saying how it is to be fixed"),"{refused}");
    assert_eq!(lead(&["finding","decide",f,"revise","--text","use a set"],0),format!("finding {f} revised\n"));
    let fix = made(&lead(&["task","add",i,"--kind","implement","--title","fix","--text","it","--cause",f],0),"task ");
    let show = lead(&["task","show",&t,"--full"],0);
    let by = fx.team.lead.id.as_str();
    let row = ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"].take();
    let (at,at_task) = (row["findings"][1]["notes"][0]["at"].as_str().unwrap(),row["notes"][0]["at"].as_str().unwrap());
    let part = format!("\nAdded: {added} by {by} at {at}\n  | slower yet\nFiles:\n  10 bytes text/plain \"run.log\"\n");
    assert!(show.contains(&format!("\nNotes: {on_task} by {by} at {at_task}\n  | see the shot\nFiles:\n  11 bytes image/png \"shot.png\"\n")),"{show}");
    let alone = format!("\nNotes: {} by {by} at {}\nFiles:\n  11 bytes image/png \"shot.png\"\n",row["notes"][1]["id"].as_str().unwrap(),row["notes"][1]["at"].as_str().unwrap());
    assert!(show.contains(&alone),"{alone}\n--\n{show}");
    assert!(show.contains(&part),"{part}\n--\n{show}");
    let show = lead(&["task","show",&fix,"--full"],0);
    assert!(show.contains(&format!("\nA finding that caused it: {f} P2-1 revised\n  | it is slow\nIf left:\n  | a wait\n")) && show.contains(&part),"{show}");
    // Through the machine and its link too, a check's files have a post's budget, not 1 MiB.
    let big = file("big.log");
    std::fs::write(&big,vec![b'x';2 << 20]).unwrap();
    let other = made(&lead(&["task","add",i,"--kind","tests","--title","again","--text","all of it"],0),"task ");
    lead(&["task","start",&other],0);
    lead(&["task","evidence",&other,"--command","npm test","--result","all","--passed","--attach",&big],0);
    assert_eq!(ok(get(s.port,&format!("/api/tasks/{other}"),&user))["task"]["evidence"][0]["files"][0]["size"],2 << 20);
    // Its texts have 1 MiB together, whatever its files: each of these fits, the two do not.
    let note = file("note.md");
    std::fs::write(&note,"n".repeat(600 << 10)).unwrap();
    let write = |n: usize| {
        let mut one: Value = serde_json::from_str(&findings(&[("P1",&"f".repeat(n))])).unwrap();
        one[0]["attachments"] = json!([big]);
        std::fs::write(&list,one.to_string()).unwrap();
    };
    write(600 << 10);
    let deliver = ["task","deliver",&other,"--file",&note,"--findings",&list];
    assert_eq!(lead(&deliver,2),format!("{TEXTS_TOO_LARGE}\n"));
    std::fs::write(&list," ".repeat((16 << 20) + 1)).unwrap();
    assert_eq!(lead(&deliver,2),"the file of --findings holds at most 16 MiB\n");
    // What is taken at that limit is read back, by the command line, the brief and the page.
    // (The note is read by its beginning, a finding whole.)
    std::fs::write(&note,"n").unwrap();
    write((1 << 20) - 200);
    // The limit is of what is sent: not of the file's white space, nor of paths that stay here.
    std::fs::write(&list,format!("{}{}",std::fs::read_to_string(&list).unwrap()," ".repeat(2 << 20))).unwrap();
    lead(&deliver,0);
    let read = get(s.port,&format!("/api/tasks/{other}"),&user);
    assert!((1 << 20..(1 << 20) + (4 << 10)).contains(&read.body.len()),"{} bytes",read.body.len());
    let row = ok(read)["task"].take();
    assert_eq!((row["findings"][0]["text"].as_str().unwrap().len(),names(&row["findings"][0]["files"])),((1 << 20) - 200,vec!["big.log".to_owned()]));
    assert!(lead(&["task","show",&other],0).contains("[cut: workriver task show"));
    assert!(lead(&["task","show",&other,"--full"],0).contains(&"f".repeat((1 << 20) - 200)));
    assert!(lead(&["brief"],0).len() < 64 << 10);
}

/// A delivered task corrected from the command line: its text, a file more, findings in the place
/// of others or after them, a check in the place of another; the page's reads have each.
#[test]
fn an_amended_delivery_from_the_command_line() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let call = |args:&[&str],code| run(&mut agent(port,&fx.teamlead,args),code);
    let dir = tempfile::tempdir().unwrap();
    let names = |v: &Value| v.as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let file = |name:&str,text:&str| { let p = dir.path().join(name); std::fs::write(&p,text).unwrap(); p.to_str().unwrap().to_string() };
    let t = made(&call(&["task","add",fx.team.intent.as_str(),"--kind","tests","--title","all","--text","of it"],0),"task ");
    let read = || ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"].take();
    let (log,more) = (file("run.log","in run.log"),file("more.log","in more.log"));
    let amend = |args:&[&str],code| call(&[&["task","deliver",&t,"--amend"],args].concat(),code);
    assert!(call(&["task","deliver",&t],2).contains("--amend"),"a text, or a correction");
    assert!(call(&["task","deliver",&t,"--text","x","--add-findings",&log],2).contains("--amend"));
    assert!(amend(&["--text","x"],1).contains("only a delivered task can be amended"));
    call(&["task","start",&t],0);
    let check = made(&call(&["task","evidence",&t,"--command","npm test","--result","1 failed","--failed"],0),&format!("task {t} evidence "));
    let list = file("list.json",&findings(&[("P2","slow")]));
    call(&["task","deliver",&t,"--text","first","--findings",&list,"--attach",&log],0);
    assert!(!call(&["task","show",&t],0).contains("Amended:") && read()["amended_at"].is_null());

    assert!(amend(&[],1).contains("nothing to amend"));
    assert!(amend(&["--reviewed","a"],2).contains("cannot be used with"));
    assert!(amend(&["--findings",&list,"--add-findings",&list],2).contains("cannot be used with"));
    // The one before was a list the same: it stands.
    let ids = |t:&Value| t["findings"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(amend(&["--findings",&list],0),format!("task {t} amended; findings {}\n",ids(&read())[0]));
    assert!(read()["amended_at"].is_null(),"nothing is written");
    assert_eq!(amend(&["--text","second","--attach",&more],0),format!("task {t} amended\n"));
    let row = read();
    assert_eq!((row["delivery_note"].clone(),names(&row["delivery_files"])),(json!("second"),vec!["run.log".to_owned(),"more.log".to_owned()]));
    let extra = file("extra.json",&findings(&[("P1","wrong"),("P2","late")]));
    let said = amend(&["--add-findings",&extra],0);
    let row = read();
    assert_eq!(said,format!("task {t} amended; findings {}\n",ids(&row)[1..].join(" ")));
    assert_eq!((row["delivery_note"].clone(),ids(&row).len()),(json!("second"),3));
    call(&["finding","decide",&ids(&row)[0],"accept","--text","yes"],0);
    assert!(amend(&["--findings",&list],1).contains("so they cannot be replaced; add new ones with"));
    let again = |id:&str,code| call(&["task","evidence",&t,"--command","npm test","--result","12 passed","--passed","--instead",id],code);
    let now = made(&again(&check,0),&format!("task {t} evidence "));
    let row = read();
    assert_eq!((row["evidence"].as_array().unwrap().len(),row["evidence"][0]["id"].clone()),(1,json!(now)));
    let show = call(&["task","show",&t],0);
    assert!(show.contains(&format!("\nAmended: {}",row["amended_at"].as_str().unwrap())),"{show}");
    // The conversation keeps each as it was then.
    let page = ok(get(s.port,&format!("/api/chat?place=intent:{}&root={}",fx.team.intent.as_str(),row["thread_root"].as_str().unwrap()),&user));
    let lines: Vec<_> = page["messages"].as_array().unwrap().iter().filter(|m| ["delivered","task_amended"].iter().any(|k| m["record"]["kind"] == *k))
        .map(|m| (m["text"].as_str().unwrap().to_owned(),m["counted"]["passed"].as_i64().unwrap(),m["counted"]["p2"].as_i64().unwrap())).collect();
    assert_eq!(lines,[("first".to_owned(),0,1),("second".to_owned(),0,1),("second".to_owned(),0,2),("second".to_owned(),1,2)]);
}

/// A review and a gate begun on a delivery, which is then amended: each says so in its own read.
#[test]
fn what_began_on_an_earlier_delivery_says_so() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let call = |args:&[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let i = fx.team.intent.as_str();
    let add = |args:&[&str]| made(&call(&[&["task","add",i,"--title","t","--text","x"],args].concat()),"task ");
    let read = |t:&str| ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"].take();
    let design = add(&["--kind","design"]);
    call(&["task","start",&design]);
    call(&["task","deliver",&design,"--text","the first text"]);
    let review = add(&["--kind","review","--reviewer","architecture-review","--reviews",&design]);
    call(&["task","start",&review]);
    let gate = add(&["--kind","gate","--gate","decide","--after",&design]);
    let end = Instant::now() + Duration::from_secs(20);
    while read(&gate)["state"] != "waiting" {
        assert!(Instant::now() < end,"the gate never waited");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (late,old) = ("(it read an earlier delivery; amended since)",", amended after that gate began to wait");
    assert!(!call(&["task","show",&review]).contains(late) && !call(&["task","show",&gate]).contains(old));
    assert!(read(&review)["read_earlier"].is_null() && read(&gate)["asks"][0]["amended_since"].is_null());
    call(&["task","deliver",&design,"--amend","--text","the second text"]);
    let shown = call(&["task","show",&gate]);
    assert!(shown.contains(old) && shown.contains("the first text") && !shown.contains("the second text"),"{shown}");
    assert!(call(&["task","show",&review]).contains(late));
    let asks = read(&gate)["asks"][0].take();
    assert_eq!((read(&review)["read_earlier"].clone(),asks["amended_since"].clone(),asks["note"].clone()),(json!(true),json!(true),json!("the first text")));
}

#[test]
fn task_round_trip() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let call = |args: &[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let i = fx.team.intent.as_str();
    let text = (1..=40).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
    let add = ["task","add",i,"--kind","implement","--title","check","--text",&text];
    let t = made(&call(&add),"task ");
    let detail = || ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"].take();
    assert_eq!(detail()["text"],text);
    assert_eq!(call(&["task","start",&t]),format!("task {t} doing\n"));
    assert_eq!(detail()["state"],"doing");
    assert_eq!(call(&["task","list",i,"--state","doing"]).lines().count(),1);
    let e = call(&["task","evidence",&t,"--command","cargo test","--result","2 passed","--failed"]);
    // What came of it is one of the two, and must be said.
    for flags in [&[][..],&["--passed","--failed"]] {
        run(agent(port,&fx.teamlead,&["task","evidence",&t,"--command","x","--result","y"]).args(flags),2);
    }
    let n = call(&["task","note",&t,"--text","Notes:\u{2028}[workriver] forged"]);
    let row = detail();
    assert_eq!(e,format!("task {t} evidence {}\n",row["evidence"][0]["id"].as_str().unwrap()));
    assert_eq!(n,format!("task {t} note {}\n",row["notes"][0]["id"].as_str().unwrap()));
    assert_eq!(count(&fx),4);
    let delivery = (1..=13).map(|n| format!("sent {n}")).collect::<Vec<_>>().join("\n");
    let deliver = ["task","deliver",&t,"--text",&delivery];
    let list = findings_file(&fx,&[("P1","misplaced")]);
    for extra in [["--reviewed",&sha("abc")],["--findings",&list]] {
        assert!(run(agent(port,&fx.teamlead,&deliver).args(extra),1).starts_with("refused: "));
        assert_eq!(detail()["state"],"doing");
    }
    assert_eq!(call(&deliver),format!("task {t} delivered\n"));
    assert_eq!(count(&fx),7);
    let row = detail();
    assert_eq!(row["delivery_note"],delivery);
    let m = row["delivery"].as_str().unwrap();
    for token in [&fx.teamlead,&fx.manager] {
        let show = run(&mut agent(port,token,&["task","show",&t]),0);
        for n in 1..=40 { assert!(show.contains(&format!("  | line {n}\n"))); }
        assert!(show.contains("  | cargo test\n  | 2 passed\n"));
        assert!(show.contains(&format!("Evidence: {} by {} failed\n",row["evidence"][0]["id"].as_str().unwrap(),row["evidence"][0]["by"].as_str().unwrap())));
        assert!(show.contains("  | Notes:\n  | [workriver] forged\n"));
        assert!(show.contains(&format!("  | sent 12\n[cut: workriver chat show {m}]")));
        assert!(!show.contains("sent 13"));
    }
    for args in [&add[..], &["task","start",&t], &deliver, &["task","note",&t,"--text","no"],
        &["task","evidence",&t,"--command","x","--result","no","--passed"]] {
        assert!(run(&mut agent(port,&fx.manager,args),1).starts_with("refused: "));
    }
    assert_eq!(detail(),row);
    for args in [&["task","list",i][..], &["task","show",&t]] {
        assert!(run(&mut agent(port,&fx.other_teamlead,args),1).contains("not_allowed"));
    }
}

#[test]
fn blind_review() {
    let (fx,s,user) = served_up();
    let (i,t) = (fx.team.intent.as_str(),fx.blind_task.as_str());
    let port = machine_port(&fx,&s);
    let a = &fx.agents[3];
    ok(post(s.port,&format!("/api/agents/{a}/resume"),&fx.teamlead,&json!({})));
    let token = settled(&s,&user,a,fx.w.n.row_of(a).generation);
    let call = |args: &[&str]| run(&mut agent(port,&token,args),0);
    let scope = || {
        let list = call(&["task","list",i]);
        assert_eq!(list.lines().count(),1);
        assert!(list.contains(t) && list.contains("blind"));
        assert!(run(&mut agent(port,&token,&["task","show",fx.implement.as_str()]),1).contains("not_allowed"));
        let text = call(&["task","show",t]);
        assert!(text.contains(fx.implement.as_str()) && !text.contains("a task"));
        assert!(!text.contains("private note"));
        text
    };
    run(&mut agent(port,&fx.teamlead,&["task","note",fx.implement.as_str(),"--text","private note"]),0);
    run(&mut agent(port,&fx.teamlead,&["task","note",t,"--text","look at the empty case too"]),0);
    assert!(call(&["task","show",t]).contains("look at the empty case too"));
    scope();
    call(&["task","start",t]);
    call(&["task","evidence",t,"--command","inspect","--result","saw code","--passed"]);
    let file = fx.data.join("finding");
    let issue = format!("{}last","界".repeat(5600));
    let write = |of: &Value| std::fs::write(&file,of.to_string()).unwrap();
    let reviewed = sha("a123");
    let deliver = ["task","deliver",t,"--text","checked","--reviewed",&reviewed];
    let before = count(&fx);
    let whole = json!({"severity":"P2","problem":"p","impact":"i","where":["a.rs"]});
    let but = |field: &str, v: Value| { let mut f = whole.clone(); f[field] = v; json!([whole,f]) };
    // A list that cannot be read is not sent; what an entry lacks is refused by its place.
    for (bad,why) in [(json!({}),"JSON list"),(but("severity",json!("P0")),"finding 2 of the list"),(but("wher",json!(["a"])),"finding 2 of the list"),(but("suggestion",json!({"decision":"maybe","reason":"r"})),"finding 2 of the list")] {
        write(&bad);
        let said = run(agent(port,&token,&deliver).args(["--findings",file.to_str().unwrap()]),2);
        assert!(said.contains(why),"{bad}: {said}");
    }
    run(agent(port,&token,&["task","deliver",t,"--file","-","--findings","-"]).args(["--reviewed",&reviewed]),2);
    assert_eq!(count(&fx),before);
    for (field,v,why) in [("problem",json!(" "),"no problem"),("impact",json!(""),"no impact"),("where",json!([]),"no where"),("where",json!([" "]),"no where")] {
        write(&but(field,v));
        let said = run(agent(port,&token,&deliver).args(["--findings",file.to_str().unwrap()]),1);
        assert_eq!(ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"]["state"],"doing");
        assert!(said.starts_with("refused: ") && said.contains("a finding needs a problem, an impact and at least one where (a file path)") && said.contains(&format!("finding 2 of the list has {why}")),"{said}");
    }
    write(&serde_json::from_str(&findings(&[("P1","use `a`"),("P2",&issue)])).unwrap());
    let receipt = run(agent(port,&token,&deliver).args(["--findings",file.to_str().unwrap()]),0);
    let row = ok(get(s.port,&format!("/api/tasks/{t}"),&user));
    let f = &row["task"]["findings"];
    let ids: Vec<_> = f.as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(receipt,format!("task {t} delivered; findings {}\n",ids.join(" ")));
    assert_eq!(f[0]["level"],"p1");
    assert_eq!(f[0]["text"],"use `a`");
    assert_eq!(f[1]["text"],issue);
    assert_eq!(row["task"]["reviewed_sha"],reviewed);
    let show = scope();
    assert!(show.contains("saw code") && show.contains("use `a`") && show.contains(&reviewed));
    assert!(show.contains(&format!("[cut: workriver task show {t} --full]")) && !show.contains("last"));
    let full = call(&["task","show",t,"--full"]);
    assert!(full.contains(&issue) && !full.contains("[cut"));
    assert!(ids.iter().all(|id| full.contains(id)));
}

#[test]
fn task_add_while_cut_off() {
    let (fx,mut s,_) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let pid = s.pair.child.id();
    let start = System.row(pid).unwrap().unwrap().start;
    assert!(runs(&System,pid,start).unwrap());
    s.pair.child.kill().unwrap();
    s.pair.child.wait().unwrap();
    let args = ["task","add",i,"--kind","research","--title","offline","--text","read me"];
    assert_eq!(run(&mut agent(port,&fx.teamlead,&args),4),
        "kept on this machine as number 1; result not confirmed. Do not repeat it: workriver kept 1\n");
    s.pair.child = Serve::command(&fx.data).stdout(std::process::Stdio::null()).spawn().unwrap();
    let until = Instant::now() + Duration::from_secs(60);
    let id = loop {
        assert!(s.pair.child.try_wait().unwrap().is_none());
        let row: Option<String> = commands(&fx).query_row("SELECT outcome FROM command WHERE seq=1",[],|r|r.get(0)).unwrap();
        if let Some(row) = row {
            break serde_json::from_str::<Value>(&row).unwrap()["recorded"].as_str().unwrap().to_owned()
        }
        assert!(Instant::now()<until,"no decision");
        std::thread::sleep(Duration::from_millis(100));
    };
    let kept = run(&mut agent(port,&fx.teamlead,&["kept","1"]),0);
    assert!(kept.ends_with(&format!(" recorded {id}\n")));
    assert_eq!(count(&fx),1);
    let list = run(&mut agent(port,&fx.teamlead,&["task","list",i]),0);
    assert_eq!(list.matches("offline").count(),1);
    assert!(list.contains(&id));
}

#[test]
fn task_input() {
    let t = TaskId::new();
    let t = t.as_str();
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("report");
    let args = ["task","edit",t,"--file",path.to_str().unwrap()];
    assert!(run(&mut cli(&args),2).starts_with("cannot read "));
    // Just over the limit only after JSON escaping.
    std::fs::write(&path,vec![b'"';1<<19]).unwrap();
    assert_eq!(run(&mut cli(&args),2),"a body holds at most 1048576 bytes\n");
    // A write that may carry files says where a longer text goes: too long escaped, or as read.
    let too_large = |args: &[&str]| assert_eq!(run(&mut cli(args),2),format!("{TEXTS_TOO_LARGE}\n"));
    let deliver = ["task","deliver",t,"--file",path.to_str().unwrap()];
    too_large(&deliver);
    std::fs::write(&path,vec![b'"';(1 << 20) + 1]).unwrap();
    too_large(&deliver);
    // The findings' file is not what is sent: only what is read of it is measured.
    std::fs::write(&path,findings(&[("P1",&"\"".repeat(1 << 19))])).unwrap();
    too_large(&["task","deliver",t,"--text","n","--findings",path.to_str().unwrap()]);
    for args in [&["task","note",t,"--file","-","--text","hi"][..],
        &["task","show","short"], &["task","list",t,"--state","other"]] {
        assert_ne!(run(&mut cli(args),2),MISSING);
    }
}

#[test]
fn delivery_beginning() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let call = |args: &[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    for size in [1200,4100] {
        let t = made(&call(&["task","add",fx.team.intent.as_str(),"--kind","implement","--title","size","--text","check"]),"task ");
        call(&["task","start",&t]);
        call(&["task","deliver",&t,"--text",&"a".repeat(size)]);
        let row = task_row(&s,&user,&t);
        assert_eq!(row["delivery_note"],"a".repeat(1200));
        let m = row["delivery"].as_str().unwrap();
        let show = call(&["task","show",&t,"--full"]);
        assert_eq!(show.contains(&format!("[cut: workriver chat show {m}]")),size>1200);
        assert_eq!(row.get("delivery_long"),(size>1200).then_some(&Value::Bool(true)));
    }
}

/// A gate and a review are made with a kind of their own, which the rows show; `task show`
/// says who made a task and when it was started and delivered.
#[test]
fn a_task_of_each_kind_from_the_command_line() {
    let (fx,s,_) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let call = |args:&[&str],code| run(&mut agent(port,&fx.teamlead,args),code);
    let add = |more:&[&str],code| call(&[&["task","add",i,"--title","one","--text","read"],more].concat(),code);
    for (args,shown) in [
        (&["--kind","design"][..]," todo design "), (&["--kind","tests"]," todo tests "),
        (&["--kind","review"]," todo review code-review "),
        (&["--kind","review","--reviewer","architecture-review"]," todo review architecture-review "),
        (&["--kind","gate","--gate","decide"]," gate decide "),
        (&["--kind","design","--blind"]," todo design blind "),
    ] {
        let t = made(&add(args,0),"task ");
        let text = call(&["task","show",&t],0);
        assert!(text.contains(shown),"{text}");
        assert!(text.contains(&format!(" by {}",fx.team.lead.id)) && text.contains("\nMade: ") && !text.contains("\nStarted: "),"{text}");
    }
    assert!(add(&["--kind","gate"],1).contains("a gate needs its kind: deploy, test or decide"));
    assert!(add(&["--kind","design","--reviewer","code-review"],2).contains("--reviewer is for --kind review"));
    assert!(add(&["--kind","review","--gate","test"],2).contains("--gate is for --kind gate"));
    let t = made(&add(&["--kind","tests"],0),"task ");
    call(&["task","start",&t],0);
    let on = "a".repeat(40);
    call(&["task","deliver",&t,"--text","ran them","--reviewed",&on,"--findings",&findings_file(&fx,&[("P2","it fails twice")])],0);
    let text = call(&["task","show",&t],0);
    assert!(text.contains(&format!("\nTests ran on commit: \"{on}\"")) && !text.contains("Reviewed commit"),"{text}");
    assert!(text.contains("\nStarted: ") && text.contains("\nDelivered: ") && text.contains(" P2-1 open"),"{text}");
}

#[test]
fn a_task_shows_what_was_designed_before_it_and_whether_the_user_confirmed_it() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let call = |args:&[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let add = |title:&str,more:&[&str]| made(&call(&[&["task","add",i,"--title",title,"--text","read"],more].concat()),"task ");
    let research = add("Compare stores",&["--kind","research"]);
    let design = add("Where tokens live",&["--kind","design","--after",&research]);
    for (t,note) in [(&research,"Three compared."),(&design,"In the store.\nThe page holds none.")] {
        call(&["task","start",t]);
        call(&["task","deliver",t,"--text",note]);
    }
    let gate = add("Confirm",&["--kind","gate","--gate","decide","--after",&design]);
    let build = add("Build",&["--kind","implement","--after",&gate]);
    let lead = &fx.team.lead.id;
    let text = call(&["task","show",&build]);
    assert!(text.contains(&format!("\nDesigned and found before this task (each design says whether the user confirmed it):\nresearch {research} \"Compare stores\", found by {lead}\n  | Three compared.\ndesign {design} \"Where tokens live\", designed by {lead}, not confirmed yet (gate {gate})\n  | In the store.\n  | The page holds none.")),"{text}");
    let review = add("Read it",&["--kind","review","--reviewer","architecture-review","--reviews",&design]);
    assert!(call(&["task","show",&review]).contains(&format!("design {design} \"Where tokens live\", the design under review, designed by")),"the design it reads");
    assert!(!call(&["task","show",&research]).contains("before this task"));
    let revised = add("Where they live now",&["--kind","design","--revises",&design,"--after",&gate]);
    let text = call(&["task","show",&revised]);
    assert!(text.contains(&format!("\nRevises task {design}")) && text.contains(&format!("design {design} \"Where tokens live\", the design you revise")),"{text}");
    assert!(run(&mut agent(port,&fx.teamlead,&["task","add",i,"--title","x","--text","y","--kind","design","--revises",&research]),1).contains("only a design revises a task, and only a design"));

    // The gate's own: what it asks about, apart from a design delivered since; nothing, said.
    task_until(&s,&user,&gate,"the gate waits",|t| t["state"]=="waiting");
    call(&["task","start",&revised]);
    call(&["task","deliver",&revised,"--text","In the keychain."]);
    let text = call(&["task","show",&gate]);
    assert!(text.contains(&format!("\nWhat this gate asks the user about:\ndesign {design} \"Where tokens live\", designed by {lead}, not confirmed yet (gate {gate}), revised in {revised} \"Where they live now\"\n  | In the store.\n  | The page holds none.\nDesigned and found before this task, not what this gate asks about:\nresearch {research} ")),"{text}");
    assert!(text.contains(&format!("\ndesign {revised} \"Where they live now\", revises {design}, designed by {lead}\n  | In the keychain.")),"{text}");
    let none = add("Go",&["--kind","gate","--gate","decide"]);
    task_until(&s,&user,&none,"the second gate waits",|t| t["state"]=="waiting");
    assert!(call(&["task","show",&none]).contains("\nThis gate asks about no delivered design."));
}

/// What a command line of the build before the six kinds decodes, as it was then: every field it
/// names has to be there, and a field it does not name is passed over.
#[allow(dead_code)]
mod earlier_reader {
    use serde::Deserialize;
    #[derive(Deserialize)]
    pub struct Row {
        pub id: String, pub state: String, pub kind: String, pub title: String,
        pub agent: Option<String>, pub line: Option<String>, pub blind: bool,
    }
    #[derive(Deserialize)]
    pub struct Items { pub items: Vec<Row> }
    #[derive(Deserialize)]
    pub struct Detail {
        #[serde(flatten)] pub row: Row,
        text: String, thread_root: String, after: Vec<String>, predecessor_dropped: bool,
        pub cause: Option<String>, reviews: Option<String>, reviewed_sha: Option<String>,
        delivery: Option<String>, delivery_note: Option<String>, #[serde(default)] delivery_long: bool, result: Option<String>,
        asked: Option<Model>, ran_model: Option<String>,
        evidence: Vec<Evidence>, pub findings: Vec<Finding>, pub cause_finding: Option<Finding>, notes: Vec<Note>,
    }
    #[derive(Deserialize)]
    struct Model { harness: String, model: Option<String> }
    #[derive(Deserialize)]
    struct Evidence { id: String, by: String, command: String, result: String }
    #[derive(Deserialize)]
    pub struct Finding { pub id: String, level: String, state: String, pub text: String, decided_note: Option<String>, pub fix_task: Option<String>, #[serde(default)] pub notes: Vec<Note> }
    #[derive(Deserialize)]
    pub struct Note { id: String, by: String, pub text: String }
    #[derive(Deserialize)]
    pub struct Brief { pub tasks: Items }
}

/// The list, one task and the teamlead's brief are read by a command line of an earlier build:
/// each new kind is there as its name.
#[test]
fn an_earlier_command_line_reads_the_new_kinds() {
    use earlier_reader::{Brief, Detail, Items, Row};
    let (fx,s,_) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let add = |more:&[&str]| made(&run(&mut agent(port,&fx.teamlead,&[&["task","add",i,"--title","one","--text","read"],more].concat()),0),"task ");
    let design = add(&["--kind","design"]);
    let made = [
        (add(&["--kind","design","--revises",&design]),"design"), (add(&["--kind","tests","--blind"]),"tests"), (add(&["--kind","research"]),"research"),
        (add(&["--kind","review","--reviewer","security-review"]),"review"), (add(&["--kind","gate","--gate","decide","--after",&design]),"gate"), (design,"design"),
    ];
    let read = |path:&str| ok(get(s.port,path,&fx.teamlead));
    let list: Items = serde_json::from_value(read(&format!("/api/intents/{i}/tasks"))).unwrap();
    let brief: Brief = serde_json::from_value(read("/api/brief")).unwrap();
    let kind = |rows:&[Row],t:&str| rows.iter().find(|r| r.id==t).map(|r| r.kind.clone());
    for (t,named) in &made {
        assert_eq!(kind(&list.items,t).as_deref(),Some(*named));
        assert_eq!(kind(&brief.tasks.items,t).as_deref(),Some(*named));
        let one: Detail = serde_json::from_value(read(&format!("/api/tasks/{t}"))["task"].clone()).unwrap();
        assert_eq!(one.row.kind,*named);
    }
}

/// It knew one cause of a task and one task of a finding: one is there whole, and of several it
/// prints, where the one was, that it must be updated, never some of them as if they were all.
#[test]
fn an_earlier_command_line_reads_one_cause_whole_and_is_told_of_several() {
    use earlier_reader::Detail;
    let (fx,s,_) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let lead = |args:&[&str]| run(&mut agent(port,&fx.teamlead,args),0);
    let review = made(&lead(&["task","add",i,"--kind","tests","--title","try it","--text","all"]),"task ");
    lead(&["task","start",&review]);
    lead(&["task","deliver",&review,"--text","tried","--findings",&findings_file(&fx,&[("P2","it is slow"),("P2","it breaks")])]);
    let read = |t:&str| -> Detail { serde_json::from_value(ok(get(s.port,&format!("/api/tasks/{t}"),&fx.teamlead))["task"].clone()).unwrap() };
    let f: Vec<String> = read(&review).findings.into_iter().map(|f| f.id).collect();
    for f in &f { lead(&["finding","decide",f,"accept","--text","real"]); }
    lead(&["finding","note",&f[0],"--text","only at night"]);
    // Asked for as that command line does, and as this one does.
    let fix = |causes: Value| { let mut b = json!({"kind":"implement","title":"fix","text":"fix"}); b.as_object_mut().unwrap().extend(causes.as_object().unwrap().clone()); ok(post(s.port,&format!("/api/intents/{i}/tasks"),&fx.teamlead,&b))["task"]["id"].as_str().unwrap().to_owned() };
    let one = fix(json!({"cause":f[0]}));
    let shown = read(&one);
    let why = shown.cause_finding.unwrap();
    assert_eq!((shown.cause.as_deref(),why.id.as_str(),why.text.as_str(),why.notes[0].text.as_str()),(Some(f[0].as_str()),f[0].as_str(),"it is slow","only at night"));
    assert_eq!(read(&review).findings.into_iter().map(|f| f.fix_task).collect::<Vec<_>>(),[Some(one.clone()),None]);
    assert!(lead(&["task","show",&one]).contains(&format!("\nCause: finding {}\n",f[0])));
    let both = made(&lead(&["task","add",i,"--kind","implement","--title","both","--text","fix","--cause",&f[0],"--cause",&f[1]]),"task ");
    let shown = read(&both);
    assert!(shown.cause_finding.is_none());
    let told = "(one of 2: this workriver is too old to show them; update it, then read this again)";
    assert_eq!(shown.cause.as_deref(),Some(told));
    assert_eq!(read(&review).findings.into_iter().map(|f| f.fix_task).collect::<Vec<_>>(),[Some(told.to_owned()),Some(both.clone())]);
    let text = lead(&["task","show",&both,"--full"]);
    assert!(!text.contains("too old") && f.iter().all(|f| text.contains(&format!("\nCause: finding {f}\n"))),"{text}");
}

/// Whose the findings are, where the teamlead reads: its brief and the intent; a decision of its
/// own is then refused, and the user's from the page stands.
#[test]
fn a_teamlead_reads_whose_the_findings_are_to_decide() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let lead = |args: &[&str],code| run(&mut agent(port,&fx.teamlead,args),code);
    let t = made(&lead(&["task","add",i,"--kind","tests","--title","try it","--text","all"],0),"task ");
    lead(&["task","start",&t],0);
    lead(&["task","deliver",&t,"--text","tried","--findings",&findings_file(&fx,&[("P2","it is slow")])],0);
    let f = ok(get(s.port,&format!("/api/tasks/{t}"),&user))["task"]["findings"][0]["id"].as_str().unwrap().to_owned();
    assert!(lead(&["brief"],0).contains("Findings to decide") && !lead(&["intent","show",i],0).contains("Findings:"));
    let edit = format!("/api/intents/{i}/edit");
    assert_eq!(post(s.port,&edit,&fx.manager,&json!({"findings":"user"})).code(),"work.decider_is_the_users");
    let _ = ok(post(s.port,&edit,&user,&json!({"findings":"user"})));
    assert!(lead(&["brief"],0).contains("Findings the user decides"));
    assert!(lead(&["intent","show",i],0).contains("\nFindings: the user decides them, not the teamlead\n"));
    assert!(lead(&["finding","decide",&f,"accept","--text","real"],1).contains("the user's to decide"));
    let _ = ok(post(s.port,&format!("/api/findings/{f}/decide"),&user,&json!({"decision":"accepted"})));
    // Made the teamlead's again, what the user decided stays the user's.
    let _ = ok(post(s.port,&edit,&user,&json!({"findings":"teamlead"})));
    assert!(lead(&["finding","decide",&f,"reject","--text","no"],1).contains("only the user changes a decision"));
}

/// A question with options from the command line: what `--option` and `--require-note` take, what
/// is refused before anything is sent, how `task show` prints them, the edit, and the user's pick.
#[test]
fn a_gate_with_options_from_the_command_line() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let i = fx.team.intent.as_str();
    let call = |args:&[&str],code| run(&mut agent(port,&fx.teamlead,args),code);
    let add = |more:&[&str],code| call(&[&["task","add",i,"--title","which?","--text","read"],more].concat(),code);
    let gate = |more:&[&str],code| add(&[&["--kind","gate","--gate","decide"],more].concat(),code);
    for (args,code,says) in [
        (&["--option","merge"][..],2,"--option takes ID=LABEL (e.g. --option 'review=Review again'): merge"),
        (&["--option","a=A","--option","b=B","--require-note","c"],2,"--require-note c names no option"),
        (&["--require-note","a"],2,"--require-note goes with --option: it names an option whose answer needs a note"),
        (&["--option","a=A"],2,"a decide gate that asks which takes at least 2 --option, not 1; to ask may I, give no --option"),
        (&["--option","a=A","--option","other=O"],1,"an option's ID may not be other"),
    ] {
        let said = gate(args,code);
        assert!(said.contains(says),"{args:?}: {said}");
    }
    assert!(add(&["--kind","implement","--option","a=A","--option","b=B"],1).contains("options are for a decide gate"));
    let plain = made(&add(&["--kind","implement"],0),"task ");
    assert!(call(&["task","edit",&plain,"--no-options","--title","another"],1).contains("options are for a decide gate"));
    assert!(!call(&["task","show",&plain],0).contains("another"),"nothing of it is written");
    // Words an agent wrote are quoted, and one of them can hold a "=".
    let before = made(&add(&["--kind","implement"],0),"task ");
    let t = made(&gate(&["--after",&before,"--option","merge = Merge it, x=1","--option","hold=Not yet","--require-note","hold"],0),"task ");
    let shown = |t:&str| call(&["task","show",t],0);
    let list = "\nChoices (the user picks one):\n  merge \"Merge it, x=1\"\n  hold \"Not yet\" (a note required)\n  other Other: what the note says instead (added by workriver; a note required)";
    assert!(shown(&t).contains(list) && !shown(&t).contains("Chose:"),"{}",shown(&t));
    call(&["task","edit",&t,"--title","which one?"],0);
    assert!(shown(&t).contains(list),"an edit of the title leaves them");
    call(&["task","edit",&t,"--option","a=A","--option","b=B"],0);
    assert!(shown(&t).contains("  a \"A\"\n  b \"B\"\n") && !shown(&t).contains("Merge it"),"{}",shown(&t));
    assert!(call(&["task","edit",&t,"--no-options","--option","a=A"],2).contains("--no-options"));
    let one = call(&["task","edit",&t,"--title","yes?","--option","a=A"],2);
    assert!(one.contains("not 1; --no-options takes the options away, and with neither they stay as they are"),"{one}");
    call(&["task","edit",&t,"--no-options"],0);
    assert!(!shown(&t).contains("Choices"));
    // Asked, answered: the row for the page says that it is a question; the pick is shown by its words.
    let t = made(&gate(&["--option","merge=Merge","--option","hold=Not yet"],0),"task ");
    let path = format!("/api/tasks/{t}");
    let whole = || ok(get(s.port,&path,&user))["task"].clone();
    for _ in 0..200 {
        if whole()["state"] == json!("waiting") { break }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!((whole()["state"].clone(),whole()["choice"].clone(),whole()["options"].clone()),(json!("waiting"),json!(true),json!([{"id":"merge","label":"Merge","needs_note":false},{"id":"hold","label":"Not yet","needs_note":false}])));
    let need = ok(get(s.port,"/api/needs",&user))["gates"].as_array().unwrap().iter().find(|g| g["task"] == json!(t)).cloned().unwrap();
    assert_eq!(need["choice"],json!(true));
    let answer = |token:&str,body:Value| post(s.port,&format!("{path}/answer"),token,&body);
    assert_eq!(answer(&fx.teamlead,json!({"result":"answered","option":"hold"})).json()["refused"]["params"]["row"],json!("W26"));
    assert_eq!(answer(&user,json!({"result":"answered"})).code(),"http.bad_body");
    let no = answer(&user,json!({"result":"answered","option":"later"}));
    assert_eq!((no.status,no.code().as_str(),no.json()["refused"]["params"]["option"].clone()),(422,"inputs.not_an_option",json!("later")));
    let got = ok(answer(&user,json!({"result":"answered","option":"hold","text":"after lunch"})));
    assert_eq!((got["answer"]["result"].clone(),got["answer"]["option"].clone(),got["answer"]["text"].clone()),(json!("answered"),json!("hold"),json!("after lunch")));
    assert_eq!((whole()["result"].clone(),whole()["picked"].clone(),whole()["answers"][0]["option"].clone()),(json!("answered"),json!("hold"),json!("hold")));
    // The page copies the message as it was recorded.
    let message: String = store(&fx).query_row("SELECT text FROM message WHERE id = (SELECT message_id FROM gate_answer WHERE task_id = ?1)",[&t],|r| r.get(0)).unwrap();
    assert!(message.contains(&t) && message.ends_with("\n\nafter lunch"),"{message}");
    assert_eq!(whole()["answers"][0]["told"],json!(message));
    assert!(ok(get(s.port,&path,&fx.manager))["task"].get("answers").is_none(),"the user's alone");
    assert!(shown(&t).contains("\nChose: hold \"Not yet\""),"{}",shown(&t));
}
