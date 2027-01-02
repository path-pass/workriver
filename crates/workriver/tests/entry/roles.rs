//! The reply itself and the command's text must both respect the caller's binding.
use super::*;

// The entry fixture restarts roles, but workers stay stopped. Only a
// live start can read through the machine, as the installed CLI does.
pub(super) fn resume(f: &mut Fx,s: &Serve,user: &str,blind: bool) {
    let id = if blind { &f.agents[3] } else { &f.worker_id };
    let token = resume_id(f,s,user,id);
    if blind { f.blind = token } else { f.worker = token }
}

fn resume_id(f:&Fx,s:&Serve,user:&str,id:&AgentId) -> String {
    let row = agent_row(s,user,id.as_str());
    assert_eq!(row["state"],"stopped");
    ok(post(s.port,&format!("/api/agents/{id}/resume"),&f.teamlead,&json!({})));
    settled(s,user,id,row["generation"].as_u64().unwrap() as u32)
}

pub(super) fn both(f: &Fx, s: &Serve, token: &str) -> (Value, String) {
    let raw = get(s.port, &format!("/api/brief?agent={}&role=manager", f.w.manager.id), token);
    assert!(raw.body.len() <= 1922 * 1024);
    let b = ok(raw);
    let text = run(&mut agent(machine_port(f,s), token, &["brief"]),0);
    (b, text)
}

fn check(b: &Value, text: &str, yes: &[&str], no: &[&str]) {
    let raw = b.to_string();
    for value in yes {
        assert!(raw.contains(value) && text.contains(value), "missing {value}");
    }
    for value in no {
        assert!(!raw.contains(value) && !text.contains(value), "leaked {value}");
    }
}

#[test]
fn brief_by_role() {
    let (mut fx,s,user) = serve_fx(Fx::with(|w,t,worker| {
        let id = w.task(t,Kind::Implement,None);
        w.work().assign(&t.tl,&id,&worker.0.id).unwrap();
        w.work().add_note(&t.tl,&id,"my note").unwrap();
        w.work().add_note(&worker.1,&id,"foreign note").unwrap();
        w.n.ask(&worker.0.id,1);
    }));
    let initial = ok(get(s.port,"/api/brief",&fx.teamlead));
    assert_eq!(initial["approvals"]["items"][0]["agent"],fx.worker_id.as_str());
    resume(&mut fx,&s,&user,false);
    resume(&mut fx,&s,&user,true);
    let (i,p) = (&fx.team.intent,&fx.w.project);
    for (token,id) in [(&fx.teamlead,&fx.team.lead.id),(&fx.worker,&fx.worker_id),(&fx.blind,&fx.agents[3])] {
        let (b,text) = both(&fx,&s,token);
        assert_eq!(b["agent"]["id"],id.as_str());
        assert!(text.starts_with(&format!("You are agent {id} ")));
        check(&b,&text,&[i.as_str()],&[fx.other.intent.as_str(),fx.requests[1].as_str(),"foreign note"]);
        if token == &fx.teamlead {
            check(&b,&text,&[p.as_str(),"first","the goal of first","gpt-lead","working",
                fx.w.remote.as_str(),"/app.worktrees","/tools.worktrees","/srv/tools","/.local",
                "infra","codex","feat/x","the line's handoff",fx.gate.as_str(),fx.requests[0].as_str(),
                fx.worker_id.as_str(),"my note"], &["/srv/infra"]);
            assert!(text.contains(&format!("agent {} worker ",fx.worker_id)));
            assert!(text.contains(&format!("line {} closed repository {} handoff ",fx.line,fx.w.remote)));
            assert!(text.contains(&format!("task {} todo review blind",fx.blind_task)));
            assert!(text.contains(&format!("harness \"codex\" on machine {}",fx.w.n.me)), "{text}");
            assert!(text.contains("not usable here") && text.contains("guide teamlead"));
            // Where a repository's rules are, for the start guide names no file: once, after the last.
            assert!(text.contains("\n  A repository's agent instructions are in AGENTS.md at its root. Without one, they are in the file there that your harness, or another, reads by itself.\nLocal files: "),"{text}");
            // What the shared folder is for, where its path is: no worker is told of it. A link git
            // would commit is taken away at once, so those left go with the worktree and leave the
            // files behind them; what is in the worktree alone is looked at before it goes. Both are asked
            // in words that no setting of git's changes (status.showUntrackedFiles).
            assert!(text.contains(&format!("/repos/{p}/.local\"\n  Big files and local settings not in git belong here, one copy for all branches on this machine \
                (one repository's own under its name). Look here for a missing file before downloading it, and download here, not into a worktree.\n  \
                Link what a line needs into its worktree, and run git check-ignore there with the link's path. If it prints nothing, a commit would carry the link: unlink it (never rm -r) and name the shared path in the task; workers are not told it.\n  \
                Before git worktree remove, read git status --ignored -unormal: all it lists is deleted (of a link, only the link, but one may have become a file). \
                Save here, under a new name, what is no build output and is nowhere else. In doubt, or if git refuses, the folder stays: name it in the handoff and go on.\n")),"{text}");
            assert_eq!(b["agents"]["items"].as_array().unwrap().len(),2);
        } else {
            check(&b,&text,&["Assigned to you."],&["my note","the goal of first",fx.gate.as_str(),"feat/x"]);
            assert!(text.contains("guide worker") && !text.contains(".local") && !text.contains("agent instructions"));
            if token == &fx.worker {
                check(&b,&text,&["do a task",p.as_str()],&[fx.implement.as_str(),"blind review"]);
            } else {
                check(&b,&text,&["do blind review"],&[p.as_str(),fx.implement.as_str()]);
            }
        }
    }
}

/// Whether a new merge request needs the user's yes is for those who order and make merges: the
/// manager and the teamlead, with or without a request in the list. A worker is told nothing of it.
#[test]
fn a_brief_says_whether_a_merge_needs_the_users_yes() {
    const ON: &str = "Each new merge request needs the user's yes in a merge gate for its commit. Requests already made go on.";
    const OFF: &str = "A new merge request without a merge gate needs no yes of the user's. A no already given holds until a yes to a new gate. \
        A merge gate is made if the user asked to be asked, or after a no if the merge is still wanted. It blocks while it waits; the teamlead may drop it.";
    let (mut fx,s,user) = served_up();
    resume(&mut fx,&s,&user,false);
    resume(&mut fx,&s,&user,true);
    let listener = TcpListener::bind(("127.0.0.1",0)).unwrap();
    // What the command prints of another service's answer.
    let printed = |token: &str,answer: &Value| {
        let body = answer.to_string();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut stream = listener.accept().unwrap().0;
                for line in std::io::BufReader::new(&stream).lines() { if line.unwrap().is_empty() { break } }
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            });
            run(&mut agent(listener.local_addr().unwrap().port(),token,&["brief"]),0)
        })
    };
    let request = fx.requests[0].as_str();
    for (yes,says) in [("user",ON),("none",OFF)] {
        ok(post(s.port,&format!("/api/projects/{}/edit",fx.w.project),&user,&json!({"merge_yes":yes})));
        for token in [&fx.manager,&fx.teamlead] {
            let (mut answer,text) = both(&fx,&s,token);
            assert_eq!(answer["merge_yes"],yes);
            assert!(text.contains(&format!("\nMerge requests: {says}\n  ")) && text.contains(request),"{text}");
            // A data service from before the switch says nothing of it, and nothing is printed of it.
            let mut older = answer.clone();
            older.as_object_mut().unwrap().remove("merge_yes");
            let text = printed(token,&older);
            assert!(text.contains(request) && !text.contains(ON) && !text.contains(OFF),"{text}");
            answer["merges"] = json!({"items":[],"more":0});
            let text = printed(token,&answer);
            // The next section begins on the very next line: no request is listed.
            assert!(text.lines().skip_while(|l| *l != format!("Merge requests: {says}")).nth(1).is_some_and(|l| !l.starts_with(' ')),"{text}");
        }
        for token in [&fx.worker,&fx.blind] {
            let (answer,text) = both(&fx,&s,token);
            assert!(answer.get("merge_yes").is_none() && !text.to_lowercase().contains("merge"),"{text}");
        }
    }
}

#[test]
fn a_worker_s_tasks_and_their_threads() {
    let mut pairs = Vec::new();
    let (mut fx,s,user) = serve_fx(Fx::with(|w,t,worker| {
        for name in ["alpha","beta"] {
            let before = w.task(t,Kind::Implement,None);
            w.work().start_task(&t.tl,&before).unwrap();
            w.work().deliver(&t.tl,&before,&note(&format!("delivery {name}"))).unwrap();
            let id = w.work().add_task(&t.tl,&t.intent,&NewTask {
                after: vec![before.clone()], ..w.new_task(t,Kind::Implement,name)
            }).unwrap();
            w.work().assign(&t.tl,&id,&worker.0.id).unwrap();
            if name == "alpha" { w.work().start_task(&worker.1,&id).unwrap() }
            pairs.push((id,before,name));
        }
        let done = w.work().add_task(&t.tl, &t.intent, &w.new_task(t,Kind::Implement,"gamma")).unwrap();
        w.work().assign(&t.tl,&done,&worker.0.id).unwrap();
        w.work().start_task(&worker.1,&done).unwrap();
        w.work().deliver(&worker.1,&done,&note("gamma delivered")).unwrap();
    }));
    resume(&mut fx,&s,&user,false);
    for n in 0..12 {
        let id = &pairs[n%2].0;
        let root = ok(get(s.port,&format!("/api/tasks/{id}"),&fx.worker))["task"]["thread_root"].clone();
        ok(post(s.port,POST,&fx.teamlead,&json!({"place":format!("intent:{}",fx.team.intent),"root":root,"text":format!("row-{n}")})));
    }
    let (b,text) = both(&fx,&s,&fx.worker);
    assert_eq!(b["recent"].as_array().unwrap().len(),10);
    for (n,row) in b["recent"].as_array().unwrap().iter().enumerate() {
        assert_eq!(row["task"],pairs[n%2].0.as_str());
        assert_eq!(row["message"]["text"],format!("row-{}",n+2));
    }
    assert_eq!(b["tasks"]["items"].as_array().unwrap().len(),2);
    check(&b,&text,&[],&["do gamma"]);
    // What a task comes after is order alone: its delivery is not in the brief.
    for (_,before,name) in &pairs {
        check(&b,&text,&[&format!("do {name}")],&[before.as_str(),&format!("delivery {name}"),fx.implement.as_str(),"the line's handoff"]);
    }
}

#[test]
fn blind_stays_blind() {
    let mut ids = None;
    let exact = large();
    let (fx,s,user) = serve_fx(Fx::with(|w,t,_| {
        let before = w.task(t,Kind::Implement,None);
        let task = w.work().add_task(&t.tl,&t.intent,&NewTask {
            blind:true, after:vec![before.clone()], reviews:Some(before.clone()),
            text:format!("{exact}終"), ..w.new_task(t,Kind::Review,"blind review")
        }).unwrap();
        let agent = w.blind_worker(t,&task,&model("codex",None)).0.id;
        ids = Some((agent,task,before));
    }));
    let (agent,t,other) = &ids.unwrap();
    let blind = resume_id(&fx,&s,&user,agent);
    let task = |id: &TaskId,op: &str,by: &str,data: Value| ok(post(s.port,&format!("/api/tasks/{id}/{op}"),by,&data));
    task(other,"start",&fx.teamlead,json!({}));
    task(other,"deliver",&fx.teamlead,json!({"note":"hidden delivery"}));
    task(t,"evidence",&fx.teamlead,json!({"command":"test","result":"hidden evidence"}));
    let root = task(t,"start",&blind,json!({}))["task"]["thread_root"].clone();
    for (root,msg) in [(root,"my thread"),(Value::Null,"other thread")] {
        ok(post(s.port,POST,&fx.teamlead,&json!({"root":root,"place":format!("intent:{}",fx.team.intent),"text":msg})));
    }
    // The operations on the project's rules, with a text in force and a suggestion that waits.
    let rules = format!("/api/projects/{}/rules",fx.w.project);
    ok(post(s.port,&rules,&user,&json!({"audience":"everyone","on":0,"text":"one"})));
    let waits = ok(post(s.port,&format!("{rules}/propose"),&fx.manager,&json!({"audience":"everyone","after":1,"text":"two","why":"why"})))["id"].as_str().unwrap().to_owned();
    let on_rules = || [
        get(s.port,&rules,&blind),
        post(s.port,&rules,&blind,&json!({"audience":"everyone","on":1,"text":"three"})),
        post(s.port,&format!("{rules}/propose"),&blind,&json!({"audience":"everyone","after":2,"text":"three","why":"why"})),
        post(s.port,&format!("/api/rules/{waits}/accept"),&blind,&json!({})),
        post(s.port,&format!("/api/rules/{waits}/decline"),&blind,&json!({})),
    ].map(|a| (a.status,a.body));
    let refused = on_rules();
    assert!(refused.iter().all(|(status,_)| *status == 403),"{refused:?}");
    for after in [false,true] {
        if after {
            task(t,"deliver",&blind,json!({"note":"delivered","reviewed_sha":sha("sha"),
                "findings":[{"level":"p1","text":"a finding","impact":"i","places":["a"]}]}));
            assert_eq!(on_rules(),refused,"the same answers once it has delivered");
        }
        let (b,text) = both(&fx,&s,&blind);
        assert!(text.contains("You are a blind worker: you see this task and its thread only."));
        assert_eq!(b["tasks"]["items"][0]["text"],exact);
        assert_eq!(b["tasks"]["items"][0]["cut"],true);
        assert!(text.contains(&format!("[cut: workriver task show {t} --full]")));
        assert!(run(&mut super::agent(machine_port(&fx,&s),&blind,&["task","show",t.as_str(),"--full"]),0).contains("終"));
        check(&b,&text,&[t.as_str(),"blind review","my thread"],
            &[other.as_str(),"hidden delivery","hidden evidence","other thread",fx.w.project.as_str()]);
        for k in ["waiting","project","evidence","findings"] { assert!(b.get(k).is_none(),"{k}"); }
    }
}

#[test]
fn source_handoff() {
    let mut cases = vec![];
    let full = format!("shared\n{}final words","文".repeat(6000));
    let (mut fx,s,user) = serve_fx(Fx::with(|w,_,_| {
        for split in [true,false] {
            let old = w.team("previous");
            let m = w.work().finish_team(&old.tl,&old.intent,&full).unwrap();
            assert_eq!(w.work().done(&w.mc,&old.intent,None).unwrap_err().code(),"work.agent_not_closed");
            w.n.set_life(&old.lead.id,"closed",false);
            let new = new_intent("next");
            let id = if split { w.work().split(&w.mc,&old.intent,&new) }
                else { w.work().supersede(&w.mc,&old.intent,&new,None) }.unwrap();
            w.work().delegate(&w.mc,&id,&w.n.me,None,Some("rules here")).unwrap();
            let lead = w.n.b.read(|v| workriver::agents::role(w.n.b,v,&w.project,Some(&id))).unwrap().unwrap();
            cases.push((lead.id,old.intent,m,split));
        }
    }));
    let port = machine_port(&fx,&s);
    resume(&mut fx,&s,&user,true);
    resume(&mut fx,&s,&user,false);
    for (lead,old,m,split) in cases {
        let token = settled(&s,&user,&lead,0);
        let (b,text) = both(&fx,&s,&token);
        check(&b,&text,&[old.as_str(),"shared","rules here"],&["previous","final words"]);
        assert!(text.contains(if split { "Split from intent" } else { "Supersedes intent" }));
        assert!(text.contains("[cut: workriver brief --handoff]"));
        assert_eq!(get(s.port,&format!("/api/messages/{m}"),&token).status,403);
        run(&mut agent(port,&token,&["chat","show",m.as_str()]),1);
        let read = run(&mut agent(port,&token,&["brief","--handoff"]),0);
        assert_eq!(read, format!("  | {}\n", full.replace('\n',"\n  | ")));
        assert_eq!(ok(get(s.port,"/api/brief?handoff=true",&token)),json!({"handoff":full}));
        run(&mut agent(port,&token,&["brief","--handoff",old.as_str()]),2);
    }
    for token in [&fx.teamlead,&fx.worker,&fx.blind,&fx.manager] {
        assert_eq!(get(s.port,"/api/brief?handoff=true",token).code(),"brief.no_handoff");
        run(&mut agent(port,token,&["brief","--handoff"]),1);
    }
}

/// R4 alone: of an intent split from its own a teamlead gets the row, by the command its message names.
#[test]
fn of_an_intent_split_from_its_own_a_teamlead_reads_the_row() {
    let (fx,s,user) = served();
    let split = format!("/api/intents/{}/split",fx.team.intent);
    let made = ok(post(s.port,&split,&user,&json!({"title":"the part","goal":"what goes"})));
    let id = made["intent"]["id"].as_str().unwrap();
    ok(post(s.port,&format!("/api/intents/{id}/delegate"),&user,&json!({"machine":fx.w.n.me.as_str()})));
    let path = format!("/api/intents/{id}");
    let all = ok(get(s.port,&path,&user));
    let seen = ok(get(s.port,&path,&fx.teamlead));
    assert!(all.as_object().unwrap().len() > 1,"{all}");
    assert_eq!(seen,json!({"intent":all["intent"]}));
    let text = run(&mut agent(machine_port(&fx,&s),&fx.teamlead,&["intent","show",id]),0);
    assert!(text.contains("the part") && text.contains("what goes") && text.contains(&format!("Split from intent {}",fx.team.intent)),"{text}");
    for (who,token) in [("its worker",&fx.worker),("its blind reviewer",&fx.blind),("another intent's teamlead",&fx.other_teamlead),("another intent's worker",&fx.other_worker)] {
        assert_eq!(get(s.port,&path,token).status,403,"{who}");
    }
}

fn large() -> String {
    let mut text = String::from("start\n\"\u{1b}");
    let bytes = serde_json::to_vec(&text).unwrap().len();
    text.push_str(&"x".repeat(16384 - bytes - 3));
    text.push('界');
    assert_eq!(serde_json::to_vec(&text).unwrap().len(),16384);
    text
}

#[test]
fn brief_max() {
    let mut ids = Vec::new();
    let exact = large();
    let over = format!("{exact}終");
    let (mut fx,s,user) = serve_fx(Fx::with(|w,t,worker| {
        for n in 0..31 {
            let id = w.work().add_task(&t.tl,&t.intent,&NewTask {
                text: if n == 0 { exact.clone() } else { over.clone() },
                ..w.new_task(t,Kind::Research,&format!("mine-{n}"))
            }).unwrap();
            w.work().assign(&t.tl,&id,&worker.0.id).unwrap();
            ids.push(id);
        }
    }));
    resume(&mut fx,&s,&user,false);
    let (b,text) = both(&fx,&s,&fx.worker);
    let rows = b["tasks"]["items"].as_array().unwrap();
    assert_eq!(rows.len(),30);
    assert_eq!(b["tasks"]["more"],1);
    for (n,r) in rows.iter().enumerate() {
        assert!(r["text"] == exact,"{n}: boundary character lost");
        assert_eq!(r["cut"],n>0);
        assert!(r.to_string().len() <= 16384+2048);
    }
    assert_eq!(b["tasks"]["items"][29]["id"],ids[29].as_str());
    assert_eq!(b["recent"].as_array().unwrap().len(),10);
    assert_eq!(text.matches("start\n  | \"").count(),30);
    check(&b,&text,&[ids[0].as_str(),ids[29].as_str()],&["終","mine-30"]);
    assert_eq!(text.lines().filter(|line| line.trim()=="1 more").count(),1);
    assert!(!text.contains('\u{1b}'));
}

#[test]
fn brief_edges() {
    let mut ids = vec![];
    let (fx,s,_) = serve_fx(Fx::with(|w,t,_| {
        for n in 0..32 {
            let id = w.task(t,Kind::Review,None);
            w.work().start_task(&t.tl,&id).unwrap();
            w.work().add_note(&t.tl,&id,&format!("private-{n}")).unwrap();
            let findings = (0..if n==0 { 32 } else { 1 }).map(|j| finding(Level::P2,&format!("issue-{n}-{j}\n{}",large()))).collect();
            w.work().deliver(&t.tl,&id,&Delivery {outputs: vec!["reported".into()],findings,reviewed_sha:Some(sha("sha"))}).unwrap();
            ids.push(id);
        }
    }));
    let (b,text) = both(&fx,&s,&fx.teamlead);
    for group in ["findings","tasks"] {
        assert_eq!(b[group]["items"].as_array().unwrap().len(),30);
    }
    assert_eq!(b["notes"].as_array().unwrap().len(),5);
    assert_eq!(b["findings"]["more"],33);
    assert_eq!(b["finding_tasks"]["items"].as_array().unwrap().len(),30);
    assert_eq!(b["finding_tasks"]["more"],2);
    assert!(text.contains(&format!("33 more findings on tasks {} {}",ids[0],ids[1])));
    let i = &fx.team.intent;
    assert!(text.contains(&format!("and 2 more tasks: workriver task list {i}")));
    assert!(text.lines().any(|l| l.trim().ends_with(&format!(" more: workriver task list {i}")) && !l.contains("findings")));
    assert!(text.contains(&format!("[cut: workriver task show {} --full]",ids[0])));
    check(&b,&text,&["issue-0-29","private-31"],&["issue-0-30","private-20"]);
}

#[test]
fn brief_edges_across_lists() {
    use workriver::ids::MachineId;
    use workriver::projects::{NewTodo,Source};
    let (fx,s,_) = serve_fx(Fx::with(|w,t,worker| {
        for n in 1..=31 {
            let title = format!("{n}-{}", "引\"\u{1b}".repeat(80));
            let name = format!("repo-{n}");
            projects::add_repository(w.n.b,&w.user,&w.project,&name,&Source::Remote {
                url:format!("https://example.org/{name}.git")
            }).unwrap();
            projects::add_machine(w.n.b,&w.user,&MachineId::parse(&workriver_unit::new_id()).unwrap(),&name).unwrap();
            projects::add_todo(w.n.b,&w.mc,&w.project,&NewTodo { title:title.clone(),text:"todo body".into(),size:None }).unwrap();
            w.intent(&title);
            let id = w.worker(t,&model("codex",None)).0.id;
            w.n.set_life(&id,"closed",false);
            w.n.ask(&worker.0.id,n);
            let line = w.line(t, &w.remote);
            w.work().close_line(&t.tl,&line,&title).unwrap();
            w.merges().request(&t.tl,&line,"feat/x",&sha("sha")).unwrap();
            w.task(t,Kind::Gate,None);
        }
        w.pass();
    }));
    for (token,other) in [(&fx.teamlead,&["lines","tasks","agents"][..]),(&fx.manager,&["todos","intents","machines"][..])] {
        let (b,text) = both(&fx,&s,token);
        for &key in ["repositories","gates","approvals","merges"].iter().chain(other) {
            let rows = b[key]["items"].as_array().unwrap();
            assert_eq!(rows.len(),30,"{key}");
            assert!(b[key]["more"].as_u64().unwrap() > 0,"{key}");
            let ids = ids(rows);
            assert!(text.contains(&ids[0]) && text.contains(&ids[29]));
            assert!(rows.iter().all(|r| r.to_string().len() <= 2048));
        }
        assert!(!text.contains('\u{1b}'));
    }
}
