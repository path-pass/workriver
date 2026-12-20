//! An agent's local HTTP request, through the two services and their real stores.
use super::*;
use serde_json::Value;

struct Agent<'a> {
    data: &'a Path,
    port: u16,
    id: &'a AgentId,
}

impl Agent<'_> {
    fn request(&self, path: &str, body: Option<Value>) -> TcpStream {
        // Use this launch's credential only for this connection. A new
        // machine start must have issued a new one before lookup works.
        let token: String = ro(self.data).query_row("SELECT secret FROM token WHERE agent_id=?1
            AND kind='agent' AND ended_at IS NULL", [self.id.as_str()], |r| r.get(0)).unwrap();
        Case::request(self.port, if body.is_some() { "POST" } else { "GET" }, path, &token, body)
    }

    fn kept(&self, n: i64) -> Value {
        let (status, row) = Case::response(self.request(&format!("/api/kept/{n}"),None));
        assert_eq!(status,200);
        assert_eq!(row["seq"],n);
        row
    }

    fn check_post(&self, n: i64, text: &str) -> Value {
        let (count, id, author, deliveries): (i64,String,String,i64) = ro(self.data).query_row(
            "SELECT count(*),id,author,(SELECT count(*) FROM delivery WHERE thing_id=m.id)
             FROM message m WHERE text=?1", [text], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!((count,author.as_str(),deliveries),(1,self.id.as_str(),1));
        let result = json!({"seq":n,"recorded":id});
        assert_eq!(self.kept(n)["outcome"],result);
        result
    }
}

fn local(root: &Path) -> (i64,i64) {
    use workriver::store::rusqlite::{Connection,OpenFlags};
    Connection::open_with_flags(root.join("machine/agents/machine.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap().query_row("SELECT count(*),count(outcome) FROM command",[],|r| Ok((r.get(0)?,r.get(1)?))).unwrap()
}

fn position(data: &Path) -> (i64, i64) {
    ro(data).query_row("SELECT command_seq,(SELECT count(*) FROM message WHERE text='first post')
        FROM machine WHERE id=?1",[node::A],|r| Ok((r.get(0)?,r.get(1)?))).unwrap()
}

pub(super) fn interrupt(run: &mut Run, root: &Path, data: &Path, port: u16, gate: UnixListener, point: &str, cut: Option<&str>) {
    let names = Names::read(data);
    let x = Agent { data, port, id: names.x.as_ref().unwrap() };
    let read = format!("/api/intents/{}", names.intent);
    assert_eq!(Case::response(x.request(&read,None)).0, 200, "agent read through the machine");
    let post = |text: &str| x.request("/api/chat/post",Some(json!({
        "place":format!("intent:{}",names.intent),"to":"teamlead","text":text
    })));
    let (stage, inserted, committed, saved) = match point {
        "KInsert" => ("inserting",0,0,0),
        "KKeep" => ("kept",1,0,0),
        "KPost" => ("data-posted",1,0,0),
        "KReply" => ("data-end",1,1,0),
        "KUpdate" => ("updating",1,1,0),
        "KSave" => ("stored-answer",1,1,1),
        _ => unreachable!(),
    };
    gate.set_nonblocking(true).unwrap();
    fs::write(root.join(stage),"").unwrap();
    let queued = matches!(point,"KUpdate"|"KSave");
    if queued { fs::write(root.join("answered"),"").unwrap(); }
    let caller = post("first post");
    caller.set_nonblocking(true).unwrap();
    let wait = |at: &str| run.until(at,End::TestAction,|| {
        let held = incoming(&gate);
        assert!(matches!(caller.peek(&mut [0]), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock),
            "caller answered before {at}");
        let log = output::trace(root);
        assert!(!log.contains("unsaved ") && !log.contains("saved 1"),"{log}");
        held
    });
    if queued {
        let mut answered = wait("answered");
        assert_eq!(Case::response(post("next post")),(200,json!({"kept":2})));
        answered.write_all(&[1]).unwrap();
    }
    let mut held = wait(stage);
    caller.set_nonblocking(false).unwrap();
    let rows = (inserted+i64::from(queued),saved);
    assert_eq!(local(root),rows);
    assert_eq!(position(data),(committed,committed));
    let original: Option<String> = ro(data).query_row("SELECT id FROM message WHERE text='first post'",
        [],|r|r.get(0)).optional().unwrap();
    println!("{point} reached ({})",if data.ends_with("machine") { "shared" } else { "separate" });
    let machine = cut.is_some_and(|s| s.starts_with('M'));
    let mut reply = None;
    if machine {
        run.machine.kill();
        let mut bytes = Vec::new();
        if let Err(e) = (&caller).read_to_end(&mut bytes) {
            assert_eq!(e.kind(),std::io::ErrorKind::ConnectionReset);
        }
        assert!(bytes.is_empty(),"answered before {stage}");
        assert_eq!(local(root),rows);
        if point == "KReply" { held.write_all(&[1]).unwrap(); }
        fs::remove_file(root.join("ready")).unwrap();
        run.machine = Service::start_with(root,"--link-machine-service",port,point,&[names.lead.as_str(),x.id.as_str()]);
        run.until("worker resumed",End::Input,|| {
            let (g,state) = ro_agent(data,x.id).unwrap();
            if g < 2 { return None }
            assert_eq!(g,2);
            assert!(!matches!(state.as_str(),"closed"|"stopped"),"{state}");
            (state=="idle").then_some(())
        });
    } else if cut.is_some() {
        run.data.take().unwrap().kill();
        assert_eq!(Case::response(caller),(200,json!({"kept":1})));
        assert_eq!(position(data),(committed,committed));
        run.data = Some(Service::start(root,"--link-data-service",port,point));
        run.until("data reopened",End::TestAction,|| root.join("reopened").exists().then_some(()));
    } else {
        held.write_all(&[1]).unwrap();
        reply = Some(Case::response(caller));
    }
    let lost = machine && inserted==0;
    if committed == 1 { assert!(original.is_some()); }
    if !lost {
        if !machine || saved == 0 { output::reached(run,root,"saved 1\n"); }
        let answer = x.check_post(1,"first post");
        assert_eq!(x.kept(1)["generation"],1);
        if let Some(id) = original { assert_eq!(answer["recorded"],id); }
        if let Some(response) = reply { assert_eq!(response,(200,answer)); }
    }
    let n = if lost { 1 } else { 2 };
    if queued {
        let log = output::reached(run,root,"saved 2\n");
        let sent = log.split_once("command 2\n").unwrap().0;
        assert!(sent.contains("stored-answer\n"),"second sent before first was saved: {log}");
        x.check_post(n,"next post");
    } else {
        let response = Case::response(post("next post"));
        assert_eq!(response,(200,x.check_post(n,"next post")));
    }
    assert_eq!(local(root),(n,n));
    assert_eq!(position(data),(n,n-1));
    let log = output::trace(root);
    let attempts = if cut.is_some() && matches!(point,"KPost"|"KReply"|"KUpdate") { 2 } else { 1 };
    assert_eq!(log.lines().filter(|l| *l=="command 1").count(),attempts,"{log}");
    assert_eq!(log.matches("data-committed 1 0\n").count(),1,"{log}");
}
