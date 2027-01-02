//! Each actor uses the CLI of its own launch. Only the page's user can answer the gate.
use super::*;
use super::team::made;

#[test]
fn whole_path_dry() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let p = fx.w.project.as_str();
    ok(post(s.port,&format!("/api/projects/{p}/edit"),&user,&json!({"merge_yes":"user"})));
    let me = fx.w.n.me.as_str();
    let project = projects::project_dir(&fx.data.canonicalize().unwrap(),&fx.w.project);
    let docs = TempDir::new().unwrap();
    let local = ok(post(s.port,&format!("/api/projects/{p}/repositories"),&user,
        &json!({"name":"manual","source":{"kind":"local","path":docs.path(),"machine":me}})));
    let manager = |args: &[&str]| run(&mut agent(port,&fx.manager,args),0);
    let d = made(&manager(&["todo","add",p,"--title","Export","--text","Write a report and document it"]),"todo ");
    let i = made(&manager(&["todo","start",&d]),&format!("todo {d} started; intent "));
    let intent = || ok(get(s.port,&format!("/api/intents/{i}"),&user));
    // The project's rules are the user's, written before this team is.
    let rules = format!("/api/projects/{p}/rules");
    ok(post(s.port,&rules,&user,&json!({"audience":"everyone","on":0,"text":"Keep a changelog."})));
    let files = TempDir::new().unwrap();
    let written = |name: &str,text: &str| { let path = files.path().join(name); std::fs::write(&path,text).unwrap(); path.to_str().unwrap().to_owned() };
    manager(&["intent","delegate",&i,"--machine",me,"--brief-file",&written("brief","Keep the heading.")]);
    assert_eq!(ok(get(s.port,&format!("/api/todos/{d}"),&user))["todo"]["intent"],i);

    let until = Instant::now()+workriver::agents::sidecars::Bounds::default().launch+Duration::from_secs(3);
    let lead_id = loop {
        let row = intent();
        assert!(row["team"]["fail_reason"].is_null(),"{}",row["team"]["fail_reason"]);
        if let Some(id) = row["team"]["lead"].as_str() { break AgentId::parse(id).unwrap() }
        assert!(Instant::now()<until,"no team for {i}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let token = settled(&s,&user,&lead_id,0);
    let lead = |args: &[&str]| run(&mut agent(port,&token,args),0);
    let channel = ["chat","read","--intent",&i];
    assert!(lead(&channel).contains("This intent is delegated to you."));
    let brief = lead(&["brief"]);
    assert!(brief.contains("\nBrief (for this intent):\n  | Keep the heading.\n") && brief.contains("\n  | Keep a changelog.\n"),"{brief}");

    // The remote repository's base is made locally. Nothing contacts its example URL.
    let app = project.join("app");
    let start_line = |repo: &str, name: &str, base: &Path| {
        let tree = project.join(format!("{name}.worktrees")).join("report");
        let path = tree.to_str().unwrap();
        assert!(brief.contains(repo) && brief.contains(base.to_str().unwrap()));
        std::fs::create_dir_all(base).unwrap();
        git(base,&["init","-q","-b","main"]);
        commit(base,"source","data\n","input");
        git(base,&["worktree","add","-q","-b","feat/report",path,"main"]);
        let line = made(&lead(&["line","add",&i,"--title",name,"--repository",repo,
            "--branch","feat/report","--base","main","--worktree",path]),"line ");
        (line,tree)
    };
    let (line,tree) = start_line(fx.w.remote.as_str(),"app",&app);
    let local_id = local["repository"]["id"].as_str().unwrap();
    let (manual,book) = start_line(local_id,"manual",docs.path());
    let dir = tree.to_str().unwrap();
    let task = made(&lead(&["task","add",&i,"--line",&line,"--kind","implement",
        "--title","Report","--text","Export the data"]),"task ");
    let a = made(&lead(&["agent","start",&i,"author","--harness","codex","--dir",dir]),"agent ");
    let author = settled(&s,&user,&AgentId::parse(&a).unwrap(),0);
    let worker = |args: &[&str]| run(&mut agent(port,&author,args),0);
    lead(&["task","assign",&task,&a]);
    let show = worker(&["task","show",&task,"--full"]);
    let root = show.lines().find_map(|l|l.strip_prefix("Thread: ")).unwrap();
    worker(&["task","start",&task]);
    let thread = ["chat","read","--intent",&i,"--thread",root];
    worker(&["chat","post","--intent",&i,"--thread",root,"--to","teamlead","--text","Which format?"]);
    assert!(lead(&thread).contains("Which format?"));
    lead(&["chat","post","--intent",&i,"--thread",root,"--to",&format!("agent:{a}"),"--text","Use CSV."]);
    assert!(worker(&thread).contains("Use CSV."));
    // The rules change while the team works: the manager suggests it and the user accepts. The
    // teamlead is told, and tells its worker, whose brief has the newest.
    assert!(worker(&["brief"]).contains("\n  | Keep a changelog.\nTasks: "));
    let suggested = made(&manager(&["rules","propose",p,"--for","everyone","--after","1","--file",&written("rules","Keep a changelog in English."),
        "--why","The manual is in English."]),"rules ");
    ok(post(s.port,&format!("/api/rules/{suggested}/accept"),&user,&json!({})));
    assert!(lead(&channel).contains("The user changed this project's rules for everyone: they are version 2 now."));
    lead(&["task","note",&task,"--text","The project's rules changed: run workriver brief."]);
    assert!(worker(&["task","show",&task,"--full"]).contains("run workriver brief"));
    for now in [worker(&["brief"]),lead(&["brief"])] {
        assert!(now.contains("\n  | Keep a changelog in English.\n") && !now.contains("Keep a changelog.\n"),"{now}");
    }
    let first = commit(&tree,"report.csv","data\n","export");
    worker(&["task","evidence",&task,"--command","git rev-parse HEAD","--result",&first,"--passed"]);
    worker(&["task","deliver",&task,"--text","CSV exported"]);
    let delivered = task_row(&s,&user,&task);
    assert_eq!(delivered["state"],"delivered");
    assert_eq!(delivered["evidence"][0]["result"],first);

    let review = made(&lead(&["task","add",&i,"--line",&line,"--kind","review","--reviews",&task,
        "--blind","--title","Check","--text","Read the export"]),"task ");
    let b = made(&lead(&["task","assign",&review,"--new","reader","--harness","claude","--dir",dir]),
        &format!("task {review} assigned to agent "));
    let reader = settled(&s,&user,&AgentId::parse(&b).unwrap(),0);
    let inspect = |args: &[&str]| run(&mut agent(port,&reader,args),0);
    assert!(!inspect(&["brief"]).contains("changelog"),"a blind reviewer reads no rules");
    inspect(&["task","start",&review]);
    let receipt = inspect(&["task","deliver",&review,"--reviewed",&first,"--text","Checked CSV",
        "--findings",&findings_file(&fx,&[("P1","No heading"),("P2","Use JSON"),("P3","Add examples")])]);
    let ids: Vec<_> = receipt.split_once("findings ").unwrap().1.split_whitespace().collect();
    assert_eq!(ids.len(),3);
    let findings = lead(&["task","show",&review,"--full"]);
    for (f,decision) in ids.iter().zip(["accept","reject","defer"]) {
        assert!(findings.contains(f));
        lead(&["finding","decide",f,decision,"--text","read it"]);
    }
    let fix = made(&lead(&["task","add",&i,"--kind","implement","--line",&line,"--cause",ids[0],
        "--title","Heading","--text","Add a heading"]),"task ");
    lead(&["task","assign",&fix,&a]);
    worker(&["task","start",&fix]);
    let candidate = commit(&tree,"report.csv","value\ndata\n","add heading");
    worker(&["task","deliver",&fix,"--text","Added heading"]);
    let checked = task_row(&s,&user,&review);
    assert_eq!(checked["reviewed_sha"],first);
    let states: Vec<_> = checked["findings"].as_array().unwrap().iter().map(|f| f["state"].as_str().unwrap()).collect();
    assert_eq!(states,["accepted","rejected","deferred"]);
    assert_eq!(checked["findings"][0]["leads_to"],serde_json::json!([fix]));
    assert_eq!(task_row(&s,&user,&fix)["causes"],serde_json::json!([ids[0]]));

    let write = made(&lead(&["task","add",&i,"--kind","implement","--line",&manual,"--after",&fix,
        "--title","Manual","--text","Document CSV"]),"task ");
    lead(&["task","assign",&write,&a]);
    worker(&["task","start",&write]);
    let written = commit(&book,"manual","CSV starts with a heading.\n","manual");
    worker(&["task","deliver",&write,"--text","Documented CSV"]);
    let gate = made(&lead(&["task","add",&i,"--line",&manual,"--kind","gate","--gate","test","--after",&write,
        "--title","Try it","--text","Check the report against the manual"]),"task ");
    task_until(&s,&user,&gate,"gate open",|t|t["state"]=="waiting");
    ok(post(s.port,&format!("/api/tasks/{gate}/answer"),&user,&json!({"result":"done"})));
    assert!(lead(&["task","show",&gate]).contains(&format!("task {gate} answered done")));

    for (l,repo,base,sha) in [(&line,fx.w.remote.as_str(),app.as_path(),&candidate),
        (&manual,local_id,docs.path(),&written)] {
        lead(&["line","close",l,"--text","Ready for main"]);
        // The user's word on the trial is no yes to a merge: that is asked of this very commit.
        let request = ["merge","request",l,"--branch","feat/report","--sha",sha];
        let refused = run(&mut agent(port,&token,&request),1);
        assert!(refused.starts_with("refused: T12: this project needs the user's yes, and the user has not been asked about merging "),"{refused}");
        let yes = made(&lead(&["task","add",&i,"--line",l,"--kind","gate","--gate","merge","--commit",sha,
            "--title","Merge the report","--text","The export has a heading. Checked against the manual. I recommend yes."]),"task ");
        task_until(&s,&user,&yes,"merge gate open",|t|t["state"]=="waiting");
        ok(post(s.port,&format!("/api/tasks/{yes}/answer"),&user,&json!({"result":"done"})));
        assert!(lead(&["task","show",&yes]).contains(&format!("task {yes} answered done")));
        let q = made(&lead(&request),"merge request ");
        let received = manager(&channel);
        assert!(received.contains(&format!("about merge_request {q}")));
        assert!(received.contains(&format!("Merge request: branch feat/report at {sha}.")));
        let reply = format!("Merge {sha} now.");
        manager(&["chat","post","--intent",&i,"--to","teamlead","--text",&reply]);
        assert!(lead(&channel).contains(&reply));
        let before = git(base,&["rev-parse","main"]);
        git(base,&["merge","--no-ff","-m","merge report",sha]);
        let actual = git(base,&["rev-parse","main"]);
        lead(&["merge","done",&q,"--sha",&actual,"--how","merge_commit"]);
        let row = intent();
        let request = row["merge_requests"].as_array().unwrap().iter().find(|r|r["id"]==q).unwrap();
        assert_eq!(request["line"],*l);
        assert_eq!(request["repository"],repo);
        assert_eq!(request["head_sha"],*sha);
        assert_eq!(request["result"]["request_sha"],*sha);
        let merged = &request["result"]["outcome"]["merged"];
        assert_eq!(merged["sha"],actual);
        assert_eq!(merged["how"],"merge_commit");
        assert_eq!(git(base,&["show","-s","--format=%P","main"]),format!("{before} {sha}"));
    }
    // What is checked after the merge is the teamlead's own task, on a line already closed: nobody is
    // assigned it, and the team does not finish while it is todo or doing.
    let live = made(&lead(&["task","add",&i,"--line",&manual,"--kind","tests","--after",&gate,
        "--title","Live","--text","Wait for the deployment and compare the live site"]),"task ");
    let early = |state: &str| assert_eq!(run(&mut agent(port,&token,&["team","finish",&i,"--text","too early"]),1),
        format!("refused: T1: task {} is {state}\n",task_row(&s,&user,&live)["no"]));
    early("Todo");
    lead(&["task","start",&live]);
    early("Doing");
    lead(&["task","deliver",&live,"--text","The live site is the candidate"]);
    let row = task_row(&s,&user,&live);
    assert_eq!((&row["agent"],&row["after"],&row["state"]),(&json!(lead_id.as_str()),&json!([gate]),&json!("delivered")));
    for id in [&a,&b] {
        lead(&["agent","close",id,"--generation","1"]);
        super::plan::wait_state(&s,&user,id,"closed");
    }
    let handoff = made(&lead(&["team","finish",&i,"--text","Report and manual merged"]),
        &format!("team of intent {i} finished; handoff "));
    super::plan::wait_state(&s,&user,lead_id.as_str(),"closed");
    assert!(manager(&channel).contains("The team is closed: the intent can be done."));
    manager(&["intent","done",&i]);
    let row = intent();
    assert_eq!(row["merge_requests"].as_array().unwrap().len(),2);
    assert_eq!(row["team"]["handoff"],handoff);
    assert_eq!(row["team"]["state"],"finished");
    assert_eq!(row["intent"]["state"],"done");
}
