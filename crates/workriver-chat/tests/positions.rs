//! The re-check of chat's positions (page.md 21.2 rule 4; chat.md 4): a position is valid
//! only for the content it was read from (a whole content ends every position read before it,
//! and the reader reads from the newest again); one message is never given twice at one
//! position; a reader that goes on to the end, through whole contents and page-machine
//! changes, holds every message.

mod common;
use common::*;
use std::collections::{BTreeMap,BTreeSet};
use workriver_chat::*;
use workriver_store::{Replace,Stream};
use workriver_unit::Side;

const S:&str="0193a000-0000-7000-8000-0000000000dd";
fn post(n:&Node,s:&str)->MessageId {n.post(&on(X),&worker(),intent_main(),s,Routing::default(),AuthorTurn(None)).unwrap()}
fn input(n:&Node,s:&str)->MessageId {n.post(&Side::Project,&user(),intent_main(),s,to(WORKER,on(X)),AuthorTurn(None)).unwrap()}
fn notice(n:&Node,s:&str)->MessageId {n.post_as_is(&on(S),&system(),intent_main(),s,Routing::default(),AuthorTurn(None)).unwrap()}
fn fwd(n:&Node, scope:&Scope, c:Cursor,l:u32)->Result<Page>{n.read(|v|n.chat.read_after(v,scope,intent_main(),c.clone(),l,scope.hub.clone()))}
fn back(n:&Node, scope:&Scope, c:Option<Cursor>,l:u32)->Page{n.read(|v|n.chat.read(v,scope,intent_main(),c.clone(),l,scope.hub.clone())).unwrap()}
fn replace(from:&Node,to:&Node,stream:&Stream) {
    let w=from.b.read_handle().build_whole(stream).unwrap();
    to.b.apply_whole(&w,Replace::Ordinary).unwrap();
}
fn one(from:&Node,to:&Node,s:&Stream) {
    let p=to.b.read_handle().progress(s).unwrap().map_or(0,|p|p.mark.seq);
    if let Some(packet)=from.b.read_handle().packets_after(s,p).unwrap().unwrap().first(){to.b.apply(packet).unwrap();}
}
fn take(p:&Page, ledger:&mut BTreeMap<String,Option<Pos>>, errors:&mut Vec<String>){
    for m in &p.messages {
        if let Some(prev)=ledger.insert(m.id.to_string(),m.pos) && !(prev.is_none() && m.pos.is_some()) {
            errors.push(format!("{} {:?} -> {:?}",m.text,prev,m.pos));
        }
    }
}
fn initial(n:&Node,s:&Scope,l:u32,held:&mut BTreeMap<String,Option<Pos>>,err:&mut Vec<String>)->Cursor{
    held.clear();
    let mut p=back(n,s,None,l);
    let c=p.upto.clone();
    loop {
        take(&p,held,err);
        if let Some(k)=p.older {p=back(n,s,Some(k),l)}else{return c}
    }
}
#[test]
fn randomized_wire_visits_and_coverage(){
    let (mut bad,mut missed,mut resets,mut wholes,mut epochs,mut alone)=(0,0,0,0,0,0);
    for seed in 0..96 {
        let mut r=fastrand::Rng::with_seed(seed);
        let (x,h,s,g)=(node(X),node(H),node(S),node(G));
        let (p,xs,ss)=(Stream::PROJECT,Stream::machine(&mid(X)),Stream::machine(&mid(S)));
        let mut scope=user();
        let mut expect=BTreeSet::<String>::new();
        let mut held=BTreeMap::new();
        let mut errors=vec![];
        let mut sizes=BTreeSet::new();
        let mut mark=initial(&g,&scope,1,&mut held,&mut errors);
        let mut trace=vec![];
        for i in 0..75 {
            let action=r.u8(0..19);
            let l=r.u32(1..=5);
            trace.push((action,l));
            match action {
                0|1=>{expect.insert(input(&h,&format!("i{i}")).to_string());}
                2|3=>{expect.insert(post(&x,&format!("w{i}")).to_string());}
                4|5=>{expect.insert(notice(&s,&format!("s{i}")).to_string());}
                6=>one(&h,&x,&p),7=>one(&s,&x,&ss),
                8=>one(&h,&g,&p),9=>one(&s,&g,&ss),10=>one(&x,&g,&xs),
                11=>{x.order_arrived(&on(X),l);}
                12|13=>{let (from,st)=match r.u8(0..3){0=>(&h,&p),1=>(&x,&xs),_=>(&s,&ss)};replace(from,&g,st); wholes+=1;}
                14=>{
                    let old=scope.hub.clone();
                    scope.hub.n+=1;
                    scope.hub.machine=if old.machine==mid(H){mid(G)}else{mid(H)};
                    assert_eq!(refused(g.read(|v|g.chat.read_after(v,&scope,intent_main(),mark.clone(),l,old.clone()))),Refusal::OtherPageMachine);
                    mark=initial(&g,&scope,l,&mut held,&mut errors); epochs+=1;
                }
                _=>{sizes.insert(l);match fwd(&g,&scope,mark,l) {
                    Ok(page)=>{take(&page,&mut held,&mut errors);mark=page.upto;}
                    Err(Error::Refused(Refusal::Gone))=>{resets+=1;mark=initial(&g,&scope,l,&mut held,&mut errors);}
                    other=>panic!("{other:?}")
                }}
            }
        }
        h.carry(&x,&p); s.carry(&x,&ss);
        while x.order_arrived(&on(X),20)==20 {}
        for (src,st) in [(&h,&p),(&s,&ss),(&x,&xs)]{src.carry(&g,st);}
        for k in 0..100 {
            let l=r.u32(1..=5);
            match fwd(&g,&scope,mark,l){
                Ok(page)=>{take(&page,&mut held,&mut errors);mark=page.upto;if page.messages.is_empty(){break}}
                Err(Error::Refused(Refusal::Gone))=>{resets+=1;mark=initial(&g,&scope,l,&mut held,&mut errors);}
                other=>panic!("{other:?}")
            }
            assert!(k<99);
        }
        if expect!=held.keys().cloned().collect() || held.values().any(Option::is_none){missed+=1;eprintln!("missing or stale at seed {seed}");}
        if !errors.is_empty(){bad+=1;if bad<=3{eprintln!("seed {seed}: {errors:?}; actions {trace:?}");}}
        if sizes.len()==5{alone+=1;}
    }
    eprintln!("96 seeds; disallowed repeat in {bad}; missing/stale final records in {missed}; whole applies {wholes}; epoch changes {epochs}; Gone restarts {resets}; all 5 forward sizes within {alone} seeds");
    assert_eq!((missed,bad),(0,0));
}
#[test]
fn placed_message_arriving_during_around_walk_is_given_once(){
    let n=node(X);let a=post(&n,"A");post(&n,"B");
    let start=n.read(|v|n.chat.read_around(v,&user(),intent_main(),a.clone(),1,hub())).unwrap();
    let c=post(&n,"C");
    let first=fwd(&n,&user(),start.newer.unwrap(),5).unwrap();
    assert_eq!(first.messages.iter().map(|m|m.text.as_str()).collect::<Vec<_>>(),["B","C"]);
    assert!(first.newer.is_none());
    let repeated=fwd(&n,&user(),first.upto,1).unwrap();
    eprintln!("C {c} was placed at 3; next response {:?}",repeated.messages.iter().map(|m|(&m.text,m.pos)).collect::<Vec<_>>());
    assert!(repeated.messages.is_empty());
}
#[test]
fn same_whole_with_other_stream_anchor_cannot_replay_read_rows(){
    let (s,g,x)=(node(S),node(G),node(X));
    let ss=Stream::machine(&mid(S));
    let a=notice(&s,"A");s.carry(&g,&ss);
    post(&x,"B"); x.carry(&g,&Stream::machine(&mid(X)));
    let start=back(&g,&user(),None,5);
    assert_eq!(start.messages.len(),2);
    replace(&s,&g,&ss);
    // A position is valid only for the content it was read from: refused, never a replay.
    assert_eq!(refused(fwd(&g,&user(),start.upto,5)),Refusal::Gone);
    let again=back(&g,&user(),None,5);
    assert_eq!(again.messages.iter().map(|m|m.id.clone()).collect::<BTreeSet<_>>(),start.messages.iter().map(|m|m.id.clone()).collect(), "unplaced A {a}: read again from the newest");
    assert!(fwd(&g,&user(),again.upto,5).unwrap().messages.is_empty());
}
#[test]
fn reused_rowid_cannot_validate_another_id(){
    let (h,g,h2)=(node(H),node(G),node(H));
    let old=input(&h,"old");h.carry(&g,&Stream::PROJECT);
    let p=back(&g,&user(),None,1);
    let rid=|id:&MessageId|g.raw().query_row("SELECT rowid FROM message WHERE id=?1",[id.as_str()],|r|r.get::<_,i64>(0)).unwrap();
    let before=rid(&old);
    let new=input(&h2,"new");
    g.take_p_whole(&h2);
    assert_eq!(before,rid(&new));assert_ne!(new,old);
    assert_eq!(refused(fwd(&g,&user(),p.upto,1)),Refusal::Gone);
}

#[test]
fn ordinary_newer_whole_must_not_hide_a_body_before_an_unchanged_anchor() {
    let (s,probe,g)=(node(S),node(G),node(G));
    let stream=Stream::machine(&mid(S));
    let ids=(1..=96).map(|i| {
        let id=format!("0193a000-0000-7000-9000-{i:012x}");
        s.write(&on(S),|u|{
            u.conn().execute("INSERT INTO message(id,owner,created_at,project_id,intent_id,author,kind,text) VALUES (?1,?2,'2026-12-04T00:00:00Z',?3,?4,'system','system',?1)",[id.as_str(),u.owner(),PROJECT,INTENT]).unwrap();Ok(())
        }).unwrap();
        id
    }).collect::<Vec<_>>();
    let whole=s.b.read_handle().build_whole(&stream).unwrap();
    probe.b.apply_whole(&whole,Replace::Ordinary).unwrap();
    let order:Vec<String>=probe.raw().prepare("SELECT id FROM message ORDER BY rowid").unwrap().query_map([],|r|r.get(0)).unwrap().collect::<std::result::Result<_,_>>().unwrap();
    // Find a prefix of increments whose anchor survives at its exact same rowid in this whole.
    // A row of the as-yet-unreplicated suffix must arrive below it.
    let k=(1..ids.len()).find(|&k|ids[k-1]==order[k-1] && order[..k].iter().any(|x|!ids[..k].contains(x))).expect("fixture needs surviving anchor with a new message below it");
    let x=node(X);
    s.carry(&x,&stream);
    assert_eq!(x.order_arrived(&on(X),100),96);
    x.carry(&g,&Stream::machine(&mid(X)));
    for _ in 0..k{one(&s,&g,&stream);}
    let mut held=BTreeMap::new();let mut errors=Vec::new();
    let mut at=initial(&g,&user(),3,&mut held,&mut errors);
    assert_eq!(held.len(),k);
    let anchor=&ids[k-1];
    g.b.apply_whole(&whole,Replace::Ordinary).unwrap();
    let ar:i64=g.raw().query_row("SELECT rowid FROM message WHERE id=?1",[anchor],|r|r.get(0)).unwrap();
    assert_eq!(ar,k as i64);
    // The whole content ended every position read before it: the reader reads from the newest.
    assert_eq!(refused(fwd(&g,&user(),at.clone(),3)),Refusal::Gone);
    at=initial(&g,&user(),3,&mut held,&mut errors);
    assert_eq!(held.len(),96);
    assert_eq!(back(&g,&user(),None,200).messages.len(),96);
    for _ in 0..2 {let page=fwd(&g,&user(),at,3).unwrap();assert!(page.messages.is_empty());at=page.upto;}
    let missing=ids.iter().filter(|i|!held.contains_key(*i)).collect::<Vec<_>>();
    eprintln!("stable anchor {anchor} at rowid {k}, {} posted, {} held, missing {missing:?}",ids.len(),held.len());
    assert!(missing.is_empty());
}


#[test]
fn midwalk_cursor_checks_its_seen_before_serving_a_page(){
    let (s,g,x)=(node(S),node(G),node(X));
    let xs=Stream::machine(&mid(X)); let ss=Stream::machine(&mid(S));
    let a=post(&x,"A");post(&x,"B");x.carry(&g,&xs);
    let anchor=notice(&s,"anchor");s.carry(&g,&ss);
    let start=g.read(|v|g.chat.read_around(v,&user(),intent_main(),a.clone(),1,hub())).unwrap();
    let end=back(&g,&user(),None,1);
    let row=||g.raw().query_row("SELECT rowid FROM message WHERE id=?1",[anchor.as_str()],|r|r.get::<_,i64>(0)).unwrap();
    let was=row();
    x.post(&on(X),&worker(),in_thread(&a),"reply",Routing::default(),AuthorTurn(None)).unwrap();x.carry(&g,&xs);
    replace(&s,&g,&ss);
    assert_ne!(was,row());
    assert_eq!(refused(fwd(&g,&user(),end.upto,1)),Refusal::Gone);
    let answer=fwd(&g,&user(),start.newer.unwrap(),1);
    match &answer { Ok(p)=>eprintln!("accepted through-order cursor after loss of anchor; got {:?}",p.messages.iter().map(|m|&m.text).collect::<Vec<_>>()),Err(e)=>eprintln!("{e:?}") };
    assert!(matches!(answer,Err(Error::Refused(Refusal::Gone))));
}

/// A whole content that removes a thread's root: a position read before it is the
/// invalid-position refusal (the content epoch is checked before the root is looked up), never
/// "the root is elsewhere"; a fresh read of the thread then says the root is gone.
#[test]
fn a_whole_content_that_removes_a_threads_root_ends_its_positions_as_invalid() {
    let (x,g,empty)=(node(X),node(G),node(X));
    let xs=Stream::machine(&mid(X));
    let root=post(&x,"root");
    let thread=in_thread(&root);
    for _ in 0..2 {x.post(&on(X),&worker(),thread.clone(),"reply",Routing::default(),AuthorTurn(None)).unwrap();}
    x.carry(&g,&xs);
    let page=g.read(|v|g.chat.read(v,&user(),thread.clone(),None,1,hub())).unwrap();
    let near=g.read(|v|g.chat.read_around(v,&user(),thread.clone(),root.clone(),1,hub())).unwrap();
    g.b.apply_whole(&empty.b.read_handle().build_whole(&xs).unwrap(),Replace::Regardless).unwrap();
    let older=refused(g.read(|v|g.chat.read(v,&user(),thread.clone(),page.older.clone(),1,hub())));
    let newer=refused(g.read(|v|g.chat.read_after(v,&user(),thread.clone(),near.newer.clone().unwrap(),1,hub())));
    let upto=refused(g.read(|v|g.chat.read_after(v,&user(),thread.clone(),page.upto.clone(),1,hub())));
    assert_eq!([older,newer,upto],[Refusal::Gone,Refusal::Gone,Refusal::Gone]);
    assert_eq!(refused(g.read(|v|g.chat.read(v,&user(),thread.clone(),None,1,hub()))),Refusal::RootElsewhere);
}
