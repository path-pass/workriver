//! Two machine services, one data service. A different executable on each
//! machine lets the fake adapter reject even a valid path on the wrong one.
use super::*;
use super::team::made;
use std::fs;

struct Remote {
    data: PathBuf,
    exe: PathBuf,
    child: Option<std::process::Child>,
}

impl Remote {
    fn new() -> (Self, Fx) {
        let dir = TempDir::new().unwrap();
        let exe = dir.path().join("remote");
        fs::copy(EXE, &exe).unwrap();
        let fx = Fx::with(|w,_,_| {
            let detected = workriver::dev::seed::harnesses(&[], &exe).unwrap();
            workriver::agents::record_harnesses(w.n.b, &mid(B), &detected.into_iter().filter(|h|h.harness=="codex").collect::<Vec<_>>()).unwrap();
        });
        let data = dir.keep();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        configure(&data, &json!({"machine_id":B,"machine_name":"second","page_port":0,"socket":fx.data.join("api.sock")}));
        (Self { data, exe, child: None }, fx)
    }

    fn connect(&mut self, s: &Serve) {
        self.child = Some(Command::new(&self.exe).args(["machine","--data"]).arg(&self.data)
            .env("SHELL",node::login_shell(&self.data,"")).spawn().unwrap());
        let line = s.stdout.recv_timeout(workriver::link::SILENCE + Duration::from_secs(1)).unwrap();
        assert_eq!(line,format!("bound {B}"));
    }

    fn cut(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            child.wait().unwrap();
        }
    }

    fn launch(&self,s:&Serve,user:&str,id:&str,dir:&Path) -> (u16,String) {
        let token = settled(s,user,&AgentId::parse(id).unwrap(),0);
        let home = self.data.join("agents").join(id);
        let read = |name:&str| serde_json::from_slice::<Value>(&fs::read(home.join(name)).unwrap()).unwrap();
        let launch = read("launch.json");
        assert_eq!(launch["generation"],1);
        assert_eq!(launch["dir"],json!(dir));
        assert_eq!(launch["harness_path"],json!(self.exe));
        assert!(!s.data.join("agents").join(id).exists());
        let pid = read("harness.json")["pid"].as_u64().unwrap();
        #[cfg(target_os="linux")]
        assert_eq!(fs::read_link(format!("/proc/{pid}/cwd")).unwrap(),dir);
        #[cfg(target_os="macos")]
        {
            let out = Command::new("/usr/sbin/lsof").args(["-a","-p",&pid.to_string(),"-d","cwd","-Fn"]).output().unwrap();
            assert!(out.status.success());
            assert!(String::from_utf8(out.stdout).unwrap().lines().any(|l|l==format!("n{}",dir.display())));
        }
        (launch["port"].as_u64().unwrap() as u16,token)
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        fs::write(workriver::dev::end_file(&self.data),b"").unwrap();
        self.cut();
        let until = Instant::now()+Duration::from_secs(20);
        while !node::procs::left(&self.data).unwrap().is_empty() {
            if Instant::now()>=until { panic!("second machine left processes") }
            std::thread::sleep(Duration::from_millis(50));
        }
        fs::remove_dir_all(&self.data).unwrap();
    }
}

#[test]
fn delegate_ready() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    let draft = || ok(post(s.port,&format!("/api/projects/{}/intents",fx.w.project),&user,
        &json!({"title":"search","goal":"fix"})))["intent"]["id"].as_str().unwrap().to_owned();
    let id = draft();
    let delegate = |id:&str, body:Value| post(s.port,&format!("/api/intents/{id}/delegate"),&user,&body);
    let unchanged = || assert_eq!(ok(get(s.port,&format!("/api/intents/{id}"),&user))["intent"]["state"],"draft");
    let choice = json!({"machine":B});
    assert_eq!(delegate(&id,choice.clone()).code(),"machine.not_connected");
    unchanged();
    remote.connect(&s);
    assert_eq!(delegate(&id,json!({"machine":B,"lead":{"harness":"claude"}})).code(),"work.lead_missing");
    unchanged();
    let mut stream = Stream::open(s.port,&user).unwrap();
    stream.next();
    remote.cut();
    loop {
        stream.change("projects");
        if ok(get(s.port,"/api/machines",&user))["items"].as_array().unwrap().iter().any(|m|m["id"]==B && m["connected"]==false) { break }
    }
    assert_eq!(delegate(&id,choice.clone()).code(),"machine.cut_off");
    unchanged();
    remote.connect(&s);
    ok(delegate(&id,choice.clone()));
    ok(delegate(&draft(),json!({"machine":A})));
    let changed = draft();
    ok(post(s.port,&format!("/api/intents/{changed}/lead"),&user,&json!({"harness":"claude"})));
    ok(delegate(&changed,json!({"machine":B,"lead":{"harness":"codex"}})));
    ok(post(s.port,&format!("/api/machines/{B}/harnesses/codex/remove"),&user,&json!({})));
    assert_eq!(delegate(&draft(),choice).code(),"work.lead_missing");
}

#[test]
fn delegate_to_second() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    remote.connect(&s);
    let pa = machine_port(&fx,&s);
    let manager = |args:&[&str]| run(&mut agent(pa,&fx.manager,args),0);
    let i = made(&manager(&["intent","add",fx.w.project.as_str(),"--title","Search","--text","Fix search"]),"intent ");
    manager(&["intent","delegate",&i,"--machine",B]);
    let intent = || ok(get(s.port,&format!("/api/intents/{i}"),&user));
    let until = Instant::now()+workriver::agents::sidecars::Bounds::default().launch+Duration::from_secs(3);
    let id = loop {
        let row = intent();
        assert!(row["team"]["fail_reason"].is_null(),"{}",row["team"]["fail_reason"]);
        if let Some(id) = row["team"]["lead"].as_str() { break id.to_owned() }
        assert!(Instant::now()<until,"no team");
        std::thread::sleep(Duration::from_millis(100));
    };
    let project = projects::project_dir(&remote.data,&fx.w.project);
    let (pb,token) = remote.launch(&s,&user,&id,&project);
    assert_ne!(pa,pb);
    let lead = |args:&[&str]| run(&mut agent(pb,&token,args),0);
    let brief = lead(&["brief"]);
    assert!(brief.contains(project.to_str().unwrap()));
    assert!(!brief.contains(s.data.to_str().unwrap()));
    let line_args = |repo:&str| ["line","add",&i,"--title","work","--repository",repo,"--branch","feat/search","--base","main"].map(str::to_owned);
    let line = |repo:&str,code| run(&mut agent(pb,&token,&line_args(repo).each_ref().map(String::as_str)),code);
    assert!(line(fx.w.local_here.as_str(),1).contains("local path"));
    let l = made(&line(fx.w.remote.as_str(),0),"line ");
    let task = made(&lead(&["task","add",&i,"--line",&l,"--kind","implement","--title","Fix","--text","Search"]),"task ");
    let a = made(&lead(&["agent","start",&i,"author","--harness","codex"]),"agent ");
    let (port,author) = remote.launch(&s,&user,&a,&project);
    assert_eq!(port,pb);
    lead(&["task","assign",&task,&a]);
    let worker = |args:&[&str]| run(&mut agent(pb,&author,args),0);
    worker(&["task","start",&task]);
    worker(&["task","evidence",&task,"--command","check","--result","found"]);
    worker(&["task","deliver",&task,"--text","done"]);
    assert_eq!(task_row(&s,&user,&task)["evidence"][0]["result"],"found");
    let review = made(&lead(&["task","add",&i,"--line",&l,"--kind","review","--reviews",&task,"--blind","--title","Check","--text","Read"]),"task ");
    let dir = project.join("review");
    fs::create_dir(&dir).unwrap();
    let b = made(&lead(&["task","assign",&review,"--new","reader","--harness","codex","--dir",dir.to_str().unwrap()]),&format!("task {review} assigned to agent "));
    let (port,reader) = remote.launch(&s,&user,&b,&dir);
    assert_eq!(port,pb);
    let inspect = |args:&[&str]| run(&mut agent(pb,&reader,args),0);
    inspect(&["task","start",&review]);
    inspect(&["task","deliver",&review,"--reviewed",&sha("abc"),"--text","checked"]);
    lead(&["line","close",&l,"--text","ready"]);
    let q = made(&lead(&["merge","request",&l,"--branch","feat/search","--sha",&sha("abc")]),"merge request ");
    assert_eq!(intent()["merge_requests"][0]["id"],q);
    assert!(manager(&["chat","read","--intent",&i]).contains(&q));
    assert_eq!(count(&fx),2);
    let db = workriver::store::rusqlite::Connection::open(remote.data.join("agents/machine.sqlite")).unwrap();
    for who in [&id,&a,&b] {
        let n:i64 = db.query_row("SELECT count(*) FROM command WHERE agent_id=?1 AND generation=1 AND outcome IS NOT NULL",[who],|r|r.get(0)).unwrap();
        assert!(n>0);
    }
}
