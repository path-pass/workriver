//! One real machine and data service. Drive the scheduler one turn at a
//! time, so a missing turn fails here without a timeout or a quiet period.
use super::*;
use crate::agents::{ActionId, output::{At,Where}};
use crate::commands::{Rig, machine::{pair, start}};
use crate::store::output::{Output as Copy, Page, Position, Row};
use serde_json::json;
use std::path::PathBuf;
use workriver_sidecar::file::{self, Writer, Tx, Item, PAGE_BYTES};

struct History {
    r: Rig,
    m: std::sync::Arc<Machine>,
    a: AgentId,
    path: PathBuf,
    file: String,
    out: &'static Copy,
}

fn row(generation: u32, seq: u64, kind: &str) -> file::Row {
    file::Row { seq, generation, turn: 1, kind: kind.into(), at: "then".into(),
        body: json!([generation,seq]), raw: None }
}

fn event(r: file::Row) -> Row {
    Row::Event { seq:r.seq, generation:r.generation, turn:r.turn, kind:r.kind,
        at:r.at, body:r.body.to_string(), part:0, item:None }
}

fn write(path: &std::path::Path, generation: u32, rows: Vec<file::Row>) {
    let (mut writer,_) = Writer::open(path,generation).unwrap();
    writer.commit(&Tx { rows, entries:vec![] }).unwrap();
}

impl History {
    fn new() -> Self {
        let (r,m) = pair();
        let a = r.w.manager.id.clone();
        let dir = workriver::dev::instance(&r.w.n.data,&a).unwrap();
        let path = dir.join("output.sqlite");
        let (_,loaded) = Writer::open(&path,1).unwrap();
        // The starts these tests make are the agent's own.
        r.w.n.raw().execute("UPDATE agent SET generation=9 WHERE id=?1",[a.as_str()]).unwrap();
        let out = r._open.parts().output;
        Self { r,m,a,path,file:loaded.file,out }
    }

    fn mark(&self,g: u32) {
        let record = self.m.sidecars.record().unwrap();
        record.accept(ActionId::launch(&self.a,g).as_str(),"launch",g,"",Some(&self.a),None).unwrap();
        record.mark(&self.a,g).unwrap();
    }

    fn append(&self, g: u32, page: Page) -> Position {
        self.out.append(&self.a,&self.file,g,&page).unwrap()
    }

    fn position(&self, g: u32) -> Position {
        self.out.position(&self.a,&self.file,g).unwrap()
    }

    fn sender(&self, g: u32) -> OutputSender<'_> {
        self.r.rt.block_on(OutputSender::open(&self.path,&self.a,g,&self.m.socket,&self.m.id,&self.r.table)).unwrap().unwrap()
    }

    fn sent(&self, generation: u32, through: u64) {
        let mut sender = self.sender(generation);
        while sender.position() < through {
            assert!(self.r.rt.block_on(sender.send()).unwrap(),"start {generation} stopped at {}", sender.position());
        }
        assert_eq!(sender.position(), through);
        assert!(!self.r.rt.block_on(sender.send()).unwrap());
    }

    // Two views produced by the writer: the data service saw the full
    // prefix, the machine recovered only the first 'kept' rows.
    fn prefix(&self, kept: u64, copied: u64) {
        let rows = |end| (1..=end).map(|n| row(1,n,"delta"));
        write(&self.path,1,rows(kept).collect());
        assert_eq!(self.append(1,Page::rows(0,copied,0,rows(copied).map(event).collect()).unwrap()).seq,copied);
    }

    fn visible(&self) -> Vec<(u32,u64)> {
        keys(&self.read(Where::End,500).items)
    }

    fn hello(&self, g: u32, head: u64) {
        let hello = serde_json::from_value(json!({"agent":self.a,"generation":g,"protocol":1,
            "turn":1,"head":head,"file":self.file,"harness":"codex"})).unwrap();
        self.m.notice(&mut HashMap::new(), &Event::Frame { conn:Conn(1), frame:ToDaemon::Hello(hello) });
    }

    fn drain<'a>(&'a self, mut walk: Walk<'a>) {
        while let Some(turn) = self.m.next_output(&mut walk) {
            walk = self.r.rt.block_on(self.m.transfer(&self.r.table,walk,turn));
            assert!(walk.stopped.is_empty() && walk.retries.is_empty(), "transfer failed");
        }
    }
}

#[test]
fn tail_reused() {
    for (kept,first) in [(97,100),(97,97),(97,105),(97,98),(100,100)] {
        let h = History::new();
        h.prefix(kept,100);
        let add = |from,to| write(&h.path,2,(from..=to).map(|n| row(2,n,"delta")).collect());
        add(kept+1,first);
        h.sent(2,if first==kept { 0 } else { first });
        add(first+1,105);
        h.sent(2,105);
        h.sent(2,105);
        let expected: Vec<_> = (1..=100).map(|n|(1,n)).chain((kept+1..=105).map(|n|(2,n))).collect();
        assert_eq!(h.visible(),expected,"new rows at or below the old head were skipped");
        assert_eq!(h.position(1).seq,100);
        assert_eq!(h.position(2).seq,105);
    }
}

#[test]
fn frame_after_partial() {
    let h = History::new();
    h.prefix(100,100);
    let prefix = Row::Event { seq:101, part:1, generation:1, turn:1, kind:"request".into(),
        at:"then".into(), body:"x".repeat(PAGE_BYTES), item:None };
    let half = h.append(1,Page::piece(100,0,prefix).unwrap());
    assert_eq!(half,Position { seq:100, bytes:PAGE_BYTES, parts:1 });
    write(&h.path,2,vec![row(2,101,"frame")]);
    let mut new = h.sender(2);
    assert!(h.r.rt.block_on(new.send()).unwrap());
    assert_eq!(new.position(),101,"the frame belongs to the new start");
    assert_eq!(h.position(1),half);
    write(&h.path,2,vec![row(2,102,"launch"),row(2,103,"request")]);
    h.sent(2,103);
    write(&h.path,3,vec![row(3,104,"frame"),row(3,105,"frame")]);
    h.sent(3,105);
    assert_eq!(h.position(2).seq,103);
    assert!(!h.r.rt.block_on(h.sender(1).send()).unwrap());
    assert_eq!(h.position(1),half);
    assert!(h.out.request(&h.a,1,101,false).unwrap().is_none());
    let ask = h.out.request(&h.a,2,103,false).unwrap().unwrap().0;
    assert_eq!(ask.body,json!([2,103]));
    assert_eq!(&h.visible()[99..],&[(1,100),(2,102),(2,103)]);
}

#[test]
fn all_starts_stored() {
    if crate::alone::in_parent() { return }
    let h = History::new();
    h.prefix(97,90);
    h.mark(1);
    h.mark(2);
    write(&h.path,2,vec![row(2,98,"delta")]);
    h.sent(2,98);
    let record = h.m.sidecars.record().unwrap();
    record.stored(&[(h.a.clone(),2)]).unwrap();
    let (active,old) = h.m.sidecars.output_starts().unwrap();
    assert!(active.is_empty());
    assert_eq!(old,[(h.a.clone(),1)],"newer proof hid the missing seven rows");
    let mut walk = Walk::default();
    walk.old.push_back(Turn::Compare { starts:old, live:false, retry:None });
    h.drain(walk);
    assert_eq!(h.position(1).seq,97);
    assert!(record.owed().unwrap().is_empty());
    assert_eq!(h.visible(),(1..=97).map(|seq|(1,seq)).chain([(2,98)]).collect::<Vec<_>>());
    // A final read and its proof straddle a later launch.
    let (free,head) = h.m.sidecars.output_head(&(h.a.clone(),2)).unwrap();
    assert!(free);
    assert_eq!(head,Some((h.file.clone(),98)));
    h.mark(3);
    h.m.sidecars.store_ends(vec![(h.a.clone(),2)],None).unwrap();
    assert_eq!(record.owed().unwrap(),[(h.a.clone(),3)]);
    let mut walk = Walk::default();
    walk.old.push_back(Turn::Compare { starts:record.owed().unwrap(),live:false,retry:None });
    h.drain(walk);
    assert!(record.owed().unwrap().is_empty(),"a start without a row is complete");
}

#[test]
fn earlier_start_while_running() {
    if crate::alone::in_parent() { return }
    let h = History::new();
    h.prefix(97,90);
    drop(start(&h.r,&h.m,1));
    let _running = start(&h.r,&h.m,2);
    write(&h.path,2,(98..=1100).map(|n|row(2,n,"delta")).collect());
    h.m.notice(&mut HashMap::new(), &Event::Report {
        agent:h.a.clone(),generation:2,report:Report::Spawned(Ok(crate::agents::ChildId(1)),Default::default()),
    });
    h.hello(2,1100);
    let mut walk = Walk::default();
    let record = h.m.sidecars.record().unwrap();
    while let Some(turn) = h.m.next_output(&mut walk) {
        walk = h.r.rt.block_on(h.m.transfer(&h.r.table,walk,turn));
        assert!(walk.stopped.is_empty() && walk.retries.is_empty());
        if record.owed().unwrap()==[(h.a.clone(),2)] && h.position(1).seq==97 {
            let n = h.position(2).seq;
            assert!((98..1100).contains(&n));
            let old = h.out.page(&h.a,&Where::After(At::new(h.file.clone(),1,90)),7).unwrap();
            assert_eq!(old.items.iter().map(|(_,i)| i.seq()).collect::<Vec<_>>(),[91,92,93,94,95,96,97]);
            h.drain(walk);
            assert_eq!(h.position(2).seq,1100);
            assert_eq!(record.owed().unwrap(),[(h.a.clone(),2)]);
            return
        }
    }
    panic!("earlier start not proved during live output: {:?}",h.position(1));
}

#[test]
fn stop_per_start() {
    let h = History::new();
    h.out.stop(&h.a,Some(&h.file),1,"refused".into());
    h.append(2,Page::rows(0,2,0,vec![event(row(2,2,"delta"))]).unwrap());
    assert_eq!(h.out.stopped(&h.a).as_deref(),Some("refused"));
    h.append(1,Page::rows(0,0,0,vec![]).unwrap());
    assert!(h.out.stopped(&h.a).is_some());
    h.append(1,Page::rows(0,1,0,vec![event(row(1,1,"delta"))]).unwrap());
    assert_eq!(h.out.stopped(&h.a),None);

    for known in [false,true] {
        let g = if known { 4 } else { 3 };
        let file = known.then(||h.file.clone());
        h.r.rt.block_on(OutputSender::unreadable(&h.m.socket,&h.m.id,&h.r.table,&h.a,g,file)).unwrap();
        assert_eq!(h.out.stopped(&h.a).as_deref(),Some("source"));
        h.append(2,Page::rows(g as u64-1,g as u64,0,vec![]).unwrap());
        assert_eq!(h.out.stopped(&h.a).as_deref(),Some("source"));
        let first = Page::rows(0,1,0,vec![]).unwrap();
        h.out.append(&h.a,"another",g,&first).unwrap();
        assert_eq!(h.out.stopped(&h.a).as_deref(),known.then_some("source"));
        h.append(g,first);
        assert_eq!(h.out.stopped(&h.a),None);
    }
    h.out.stop(&h.a,Some(&h.file),1,"first".into());
    h.out.stop(&h.a,Some(&h.file),2,"second".into());
    assert_eq!(h.out.stopped(&h.a).as_deref(),Some("second"));
    h.append(2,Page::rows(4,5,0,vec![]).unwrap());
    assert_eq!(h.out.stopped(&h.a).as_deref(),Some("first"));
    h.append(1,Page::rows(0,1,0,vec![]).unwrap());
    assert_eq!(h.out.stopped(&h.a).as_deref(),Some("first"),"replayed page");
    h.append(1,Page::rows(1,2,0,vec![]).unwrap());
    assert_eq!(h.out.stopped(&h.a),None);
}

#[test]
fn missing_start_is_refused_without_progress() {
    use std::io::{Read,Write};
    let h = History::new();
    h.prefix(1,1);
    let refused = |body: &serde_json::Value| {
        let mut socket = std::os::unix::net::UnixStream::connect(&h.m.socket).unwrap();
        write!(socket,"POST /api/v1/output HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nx-workriver-machine: {}\r\nx-workriver-command-table: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",h.m.id,h.r.table,body.to_string().len()).unwrap();
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 400 "),"{response}");
        assert_eq!(h.position(1).seq,1);
        assert_eq!(h.out.stopped(&h.a),None);
        response.split_once("\r\n\r\n").unwrap().1.to_owned()
    };
    refused(&json!({"compare":[[h.a,h.file,2]]}));
    let expected = "expected an agent and its start number";
    for mut body in [
        json!({"agent":h.a,"file":h.file,"page":{"Rows":{"after":1,"through":2,"rows":[]}}}),
        json!({"agent":h.a,"file":h.file}),
        json!({"agent":h.a,"stopped":"source"}),
    ] {
        assert_eq!(refused(&body),expected);
        body["generation"] = json!(0);
        assert_eq!(refused(&body),expected);
    }
}

#[test]
fn a_partial_lost_at_the_source_can_be_proved_without_hiding_the_next_large_row() {
    if crate::alone::in_parent() { return }
    let h = History::new();
    h.prefix(100,100);
    h.mark(1);
    let piece = |generation,body: &str| Page::piece(100,0,Row::Event {
        seq:101, generation, turn:1, kind:"delta".into(), at:"then".into(),
        part:1, body:body.into(), item:None,
    }).unwrap();
    let half = h.append(1,piece(1,"old"));
    let mut large = row(2,101,"delta");
    large.body = json!("a".repeat(PAGE_BYTES+10));
    write(&h.path,2,vec![large,row(2,102,"request")]);
    h.mark(2);
    let mut sender = h.sender(2);
    assert_eq!(sender.position(),0);
    assert!(h.r.rt.block_on(sender.send()).unwrap());
    assert_eq!(h.position(2),Position { seq:100,bytes:0,parts:0 });
    // The first answer was lost. Resume even if the split now differs.
    let first = h.append(2,piece(2,"\"aa"));
    assert_eq!(first,Position { seq:100,bytes:3,parts:1 });
    drop(sender);
    h.sent(2,102);
    assert_eq!(h.append(1,piece(1,"old")),half);
    let record = h.m.sidecars.record().unwrap();
    let mut walk = Walk::default();
    walk.old.push_back(Turn::Compare { starts:record.owed().unwrap(),live:false,retry:None });
    h.drain(walk);
    assert!(record.owed().unwrap().is_empty());
    assert_eq!(h.position(1),half);
    let items = h.out.page(&h.a,&Where::End,3).unwrap().items.into_iter().map(|(_,i)| i).collect::<Vec<_>>();
    assert!(matches!(items.as_slice(),[Item::Row(old),Item::Large {seq:101,generation:2,body,..},Item::Row(ask)]
        if old.seq==100 && *body==PAGE_BYTES+12 && ask.seq==102));
}

#[test]
fn the_first_row_during_comparison_gets_its_own_turn() {
    if crate::alone::in_parent() { return }
    let h = History::new();
    h.prefix(97,100);
    drop(start(&h.r,&h.m,1));
    let _running = start(&h.r,&h.m,2);
    let (active,old) = h.m.sidecars.output_starts().unwrap();
    assert_eq!(active,[(h.a.clone(),2)]);
    assert_eq!(old,[(h.a.clone(),1)]);
    let m = h.m.clone();
    let path = h.path.clone();
    let agent = h.a.clone();
    let first = std::sync::Once::new();
    // The active head is already in flight. The writer can acquire the
    // database and announce its first row before the answer comes back.
    assert!(h.r._open.link().gates.answering_output.set(Box::new(move || {
        first.call_once(|| {
            write(&path,2,vec![row(2,98,"launch")]);
            let mut connections = HashMap::from([(Conn(1),(agent.clone(),2))]);
            m.notice(&mut connections,&Event::Frame { conn:Conn(1),frame:ToDaemon::Head { head:98,background:None } });
        });
        None
    })).is_ok());
    let mut walk = Walk::default();
    walk.first.push_back(Turn::Compare { starts:active, live:true, retry:None });
    walk.old.push_back(Turn::Compare { starts:old, live:false, retry:None });
    h.drain(walk);
    assert_eq!(h.position(1).seq,100);
    assert_eq!(h.position(2).seq,98);
    assert_eq!(h.m.sidecars.record().unwrap().owed().unwrap(),[(h.a.clone(),2)]);
    assert_eq!(&h.visible()[99..],&[(1,100),(2,98)]);
}

#[test]
fn a_level_comparison_clears_the_stop_for_a_fully_stored_start() {
    if crate::alone::in_parent() { return }
    let h = History::new();
    h.prefix(97,97);
    h.mark(1);
    h.mark(2);
    h.r.rt.block_on(OutputSender::unreadable(&h.m.socket,&h.m.id,&h.r.table,&h.a,1,None)).unwrap();
    assert_eq!(h.out.stopped(&h.a).as_deref(),Some("source"));
    write(&h.path,2,vec![row(2,98,"delta")]);
    let mut walk = Walk::default();
    let record = h.m.sidecars.record().unwrap();
    walk.old.push_back(Turn::Compare { starts:record.owed().unwrap(),live:false,retry:None });
    h.drain(walk);
    assert!(record.owed().unwrap().is_empty());
    assert_eq!(h.out.stopped(&h.a),None);
}

/// An adopted start has no child here, so no exit notice proves it. The later
/// launch finds it still being sent.
#[test]
fn an_earlier_start_already_being_sent_is_proved_by_its_last_page() {
    if crate::alone::in_parent() { return }
    let h = History::new();
    drop(start(&h.r,&h.m,1));
    write(&h.path,1,(1..=1100).map(|n|row(1,n,"delta")).collect());
    h.hello(1,1100);
    let mut walk = Walk::default();
    let turn = h.m.next_output(&mut walk).unwrap();
    walk = h.r.rt.block_on(h.m.transfer(&h.r.table,walk,turn));
    assert!(walk.sending.contains_key(&(h.a.clone(),1)));
    let _running = start(&h.r,&h.m,2);
    h.m.notice(&mut HashMap::new(), &Event::Report {
        agent:h.a.clone(),generation:2,report:Report::Spawned(Ok(crate::agents::ChildId(1)),Default::default()),
    });
    h.drain(walk);
    assert_eq!(h.position(1).seq,1100);
    assert_eq!(h.m.sidecars.record().unwrap().owed().unwrap(),[(h.a.clone(),2)]);
}

fn keys(items: &[(At,Item)]) -> Vec<(u32,u64)> {
    items.iter().map(|(key,item)| match item {
        Item::Row(r) => {
            assert_eq!((Some(r.generation),r.seq),(key.generation,key.seq));
            assert_eq!(r.body,json!([r.generation,r.seq]));
            (r.generation,r.seq)
        }
        _ => panic!("unexpected item {item:?}"),
    }).collect()
}

impl History {
    fn copy_rows(&self, file: &str, g: u32, after: u64, first: u64, end: u64) {
        let rows = (first..=end).map(|seq| event(row(g,seq,"delta"))).collect();
        let page = Page::rows(after,end,0,rows).unwrap();
        assert_eq!(self.out.append(&self.a,file,g,&page).unwrap().seq,end);
    }

    fn read(&self, from: Where, n: usize) -> crate::agents::output::OutputPage {
        self.out.page(&self.a,&from,n).unwrap()
    }
}

#[test]
fn one_history() {
    let h = History::new();
    let empty = h.read(Where::End,2);
    // The middle start, in a different file, arrives first.
    h.copy_rows("b",2,0,1,4);
    h.copy_rows(&h.file,3,0,4,6);
    h.copy_rows(&h.file,1,0,1,3);
    let expected = [(1,1),(1,2),(1,3),(2,1),(2,2),(2,3),(2,4),(3,4),(3,5),(3,6)];
    assert_eq!(h.visible(),expected);
    for n in 1..=expected.len() {
        let mut seen = vec![];
        let mut read = Where::After(empty.upto.clone());
        loop {
            let page = h.read(read,n);
            assert!(!page.items.is_empty() && page.items.len()<=n);
            seen.extend(keys(&page.items));
            assert!(seen.len()<=expected.len());
            let Some(next) = page.newer else { break };
            read = Where::After(next);
        }
        assert_eq!(seen,expected);
        let mut read = Where::End;
        seen.clear();
        loop {
            let page = h.read(read,n);
            assert!(!page.items.is_empty() && page.items.len()<=n);
            seen.splice(..0,keys(&page.items));
            assert!(seen.len()<=expected.len());
            let Some(next) = page.older else { break };
            read = Where::Before(next);
        }
        assert_eq!(seen,expected);
    }
}

#[test]
fn one_history_late_rows_at_105() {
    let h = History::new();
    h.prefix(97,90);
    h.copy_rows(&h.file,2,0,98,105);
    let seen = h.read(Where::End,20);
    assert_eq!(seen.upto.seq,105);
    h.copy_rows(&h.file,1,90,91,97);
    let late = h.read(Where::After(seen.upto),10);
    assert_eq!(keys(&late.items),(91..=97).map(|n|(1,n)).collect::<Vec<_>>());
    assert!(h.read(Where::After(late.upto.clone()),10).items.is_empty());
    h.copy_rows(&h.file,2,105,106,106);
    assert_eq!(keys(&h.read(Where::After(late.upto),10).items),[(2,106)]);
}

#[test]
fn one_history_follows_reused_numbers_from_100() {
    let h = History::new();
    h.prefix(97,100);
    let seen = h.read(Where::End,3);
    h.copy_rows(&h.file,2,0,98,105);
    assert_eq!(keys(&h.read(Where::After(seen.upto),3).items),[(2,98),(2,99),(2,100)]);
}

#[test]
fn one_history_before_reused_98() {
    let h = History::new();
    h.prefix(97,100);
    h.copy_rows(&h.file,2,0,98,105);
    let seen = h.read(Where::End,8);
    assert_eq!(keys(&h.read(Where::Before(seen.older.unwrap()),3).items),[(1,98),(1,99),(1,100)]);
}

#[test]
fn approval_from_earlier_start() {
    let h = History::new();
    for (file,generation) in [(&*h.file,1),("other",2)] {
        let rows = ["request","tool","tool"].into_iter().enumerate().map(|(n,kind)| Row::Event {
            generation,seq:n as u64+1,part:0,turn:1,at:"then".into(),kind:kind.into(),
            body:json!({"item":"same","source":generation,"index":n}).to_string(),item:Some("same".into())
        }).collect();
        h.out.append(&h.a,file,generation,&Page::rows(0,3,0,rows).unwrap()).unwrap();
    }
    let (ask,tool) = h.out.request(&h.a,1,1,true).unwrap().expect("request in the first file");
    assert_eq!(ask.body,json!({"item":"same","source":1,"index":0}));
    assert_eq!(tool.unwrap().body,json!({"item":"same","source":1,"index":2}));
    assert!(h.out.request(&h.a,1,1,false).unwrap().unwrap().1.is_none());
}

#[test]
fn one_history_writes_ahead_of_the_cursor_wait_for_the_next_batch() {
    let h = History::new();
    h.copy_rows(&h.file,1,0,1,2);
    let end = h.read(Where::End,2);
    h.copy_rows(&h.file,1,2,3,6);
    let first = h.read(Where::After(end.upto),2);
    let mut rows = keys(&first.items);
    let mut next = first.newer.unwrap();
    h.copy_rows(&h.file,1,6,7,8);
    // Finish this batch, read the next, then confirm there is nothing left.
    for _ in 0..3 {
        let page = h.read(Where::After(next),2);
        rows.extend(keys(&page.items));
        next = page.upto;
    }
    assert_eq!(rows,[(1,3),(1,4),(1,5),(1,6),(1,7),(1,8)]);
}

#[test]
fn one_history_late_ranges_are_paged_without_replaying_the_middle() {
    let h = History::new();
    h.copy_rows(&h.file,1,0,1,10);
    h.copy_rows("b",2,0,1,10);
    h.copy_rows(&h.file,3,0,20,30);
    let first = h.read(Where::End,100);
    h.copy_rows("b",2,10,11,13);
    h.copy_rows(&h.file,1,10,11,13);
    h.copy_rows(&h.file,3,30,31,32);
    let mut next = first.upto;
    let mut rows = vec![];
    for n in 0..8 {
        let page = h.read(Where::After(next),2);
        rows.extend(keys(&page.items));
        next = page.upto;
        // More rows arrive behind the position of an unfinished read.
        if n == 1 {
            h.copy_rows(&h.file,1,13,14,15);
        }
        if page.items.is_empty() {
            assert!(page.newer.is_none());
            break
        }
    }
    rows.sort();
    assert_eq!(rows,[(1,11),(1,12),(1,13),(1,14),(1,15),(2,11),(2,12),(2,13),(3,31),(3,32)]);
}

#[test]
fn one_history_spans_frames_and_waits_for_a_final_piece() {
    let h = History::new();
    h.prefix(1,1);
    let old = h.read(Where::End,1);
    h.out.append(&h.a,"b",2,&Page::rows(0,500,0,vec![]).unwrap()).unwrap();
    h.out.append(&h.a,"b",2,&Page::rows(500,1000,0,vec![]).unwrap()).unwrap();
    let frames = h.read(Where::After(old.upto),1);
    assert!(frames.items.is_empty() && frames.newer.is_none());
    assert_eq!(frames.upto.seq,1000);
    h.copy_rows(&h.file,3,0,2,2);
    let piece = |part,body: String| Row::Event { seq:2,part,generation:1,turn:1,kind:"message".into(),
        at:"then".into(),body,item:None };
    h.append(1,Page::piece(1,0,piece(1,"x".repeat(PAGE_BYTES))).unwrap());
    let full = h.read(Where::After(frames.upto),1);
    assert_eq!(keys(&full.items),[(3,2)]);
    h.append(1,Page::rows(1,2,PAGE_BYTES,vec![piece(2,"y".into())]).unwrap());
    let late = h.read(Where::After(full.upto),1);
    assert!(matches!(late.items.as_slice(),[(_,Item::Large {generation:1,seq:2,body,..})] if *body==PAGE_BYTES+1));
    let end = h.read(Where::End,1);
    let previous = h.read(Where::Before(end.older.unwrap()),1);
    assert_eq!(previous.items,late.items);
    assert_eq!(keys(&h.read(Where::Before(previous.older.unwrap()),1).items),[(1,1)]);
}

#[test]
fn one_history_obeys_the_page_limits_across_files() {
    let h = History::new();
    h.copy_rows("other",2,0,1,499);
    h.copy_rows(&h.file,1,0,1,2);
    let p = h.read(Where::End,1000);
    assert_eq!(p.items.len(),500);
    assert_eq!(keys(&p.items)[0],(1,2));
    assert_eq!(keys(&h.read(Where::Before(p.older.unwrap()),500).items),[(1,1)]);
    let mut big = row(3,3,"message");
    big.body=json!("z".repeat(PAGE_BYTES-2));
    h.append(3,Page::rows(0,3,0,vec![event(big)]).unwrap());
    let p = h.read(Where::End,500);
    assert_eq!(p.items.len(),1);
    assert_eq!(keys(&h.read(Where::Before(p.older.unwrap()),1).items),[(2,499)]);
}
