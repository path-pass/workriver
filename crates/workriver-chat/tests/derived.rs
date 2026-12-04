//! Chat's derived record (data.md 6.3): kept in the unit that changes what it derives from (a
//! local write, an apply, a whole content), read by a snapshot as it was, rebuilt whole at open
//! when any part of it is missing, and a store that cannot write is not upgraded.

mod common;
use common::*;
use workriver_chat::*;
use workriver_store::{Stream,Store,Replace};
use workriver_store::rusqlite::Connection;
use workriver_unit::Side;
use std::os::unix::fs::PermissionsExt;

fn count(c:&Connection,t:&str)->i64{c.query_row(&format!("SELECT count(*) FROM {t}"),[],|r|r.get(0)).unwrap()}
fn pending(n:&Node,text:&str)->Result<MessageId>{n.post(&Side::Project,&user(),intent_main(),text,to(WORKER,on(X)),AuthorTurn(None))}
#[test]
fn apply_note_replace_upgrade_and_read_only_snapshot(){
    let (h,x,g)=(node(H),node(X),node(G));
    let a=pending(&h,"a").unwrap();
    let r=g.b.read_handle().reader().unwrap();
    r.execute_batch("BEGIN").unwrap(); assert_eq!(count(&r,"message"),0);
    h.carry(&g,&Stream::PROJECT);
    assert_eq!(count(&r,"message"),0);r.execute_batch("COMMIT").unwrap();
    assert_eq!(count(&r,"chat_unplaced"),1,"the apply's own unit noted it");
    assert_eq!(g.page(&user(),intent_main()).messages[0].id,a);
    assert_eq!(g.order_arrived(&on(G),1),0);assert_eq!(count(&r,"chat_unplaced"),1);
    h.carry(&x,&Stream::PROJECT);assert_eq!(x.order_arrived(&on(X),1),1);
    x.carry(&g,&Stream::machine(&mid(X)));
    assert_eq!(count(&r,"chat_unplaced"),0,"the incoming order's own unit noted it");
    let page=g.page(&user(),intent_main());assert_eq!(page.messages.len(),1);assert_eq!(page.messages[0].pos,Some(1));
    let w=h.b.read_handle().build_whole(&Stream::PROJECT).unwrap();
    g.b.apply_whole(&w,Replace::Ordinary).unwrap();
    assert_eq!((count(&r,"chat_noted"),count(&r,"chat_unplaced")),(2,0),"a whole content derives the record anew in its unit");
    assert_eq!(g.page(&user(),intent_main()).messages.len(),1);
    assert!(r.execute("DELETE FROM chat_noted",[]).is_err());
    drop(r);
    // Same-version shape before this change, durable chat and its order present.
    g.raw().execute_batch("DROP TABLE chat_unplaced; DROP TABLE chat_late; DROP TABLE chat_noted; DROP INDEX message_arrival; DROP INDEX message_arrival_project;").unwrap();
    let g=g.reopen();assert_eq!(count(&g.raw(),"chat_noted"),2);
    assert_eq!(g.page(&user(),intent_main()).messages[0].pos,Some(1));
    // Force a cache-only SQL error after constructing the store to test failure boundaries.
    g.raw().execute_batch("DROP TABLE chat_noted").unwrap();
    let before=count(&g.raw(),"message");
    let err=pending(&g,"cache fault").unwrap_err();
    eprintln!("derived-only fault: {err:?}");assert_eq!(count(&g.raw(),"message"),before);
    let g=g.reopen();pending(&g,"retry").unwrap();
}
#[test]
fn another_process_cannot_open_the_writer_and_readonly_db_cannot_upgrade(){
    if let Ok(path)=std::env::var("RECHECK_LOCK_PATH"){
        assert!(matches!(Store::open(std::path::Path::new(&path),&mid(X),&schema()),Err(workriver_store::Error::WriterHeld)));return
    }
    let n=node(X);
    let child=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact","another_process_cannot_open_the_writer_and_readonly_db_cannot_upgrade"])
        .env("RECHECK_LOCK_PATH",n.path()).output().unwrap();
    assert!(child.status.success());assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
    let path=n.path();let Node{dir,b,chat,..}=n;drop(chat);drop(b);
    let c=Connection::open(&path).unwrap();c.execute_batch("DROP TABLE chat_noted").unwrap();drop(c);
    std::fs::set_permissions(&path,std::fs::Permissions::from_mode(0o444)).unwrap();
    let frozen=Store::open(&path,&mid(X),&schema());assert!(frozen.is_err());
    std::fs::set_permissions(&path,std::fs::Permissions::from_mode(0o600)).unwrap();
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let e=entry.unwrap();eprintln!("after read-only open: {:?} mode {:o}",e.file_name(),e.metadata().unwrap().permissions().mode());
        std::fs::set_permissions(e.path(),std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let live=Store::open(&path,&mid(X),&schema()).unwrap();assert_eq!(count(&live.read_handle().reader().unwrap(),"chat_noted"),2);
    drop(live);drop(dir);
}

#[test]
fn recreating_a_missing_candidate_table_rebuilds_its_contents(){
    let n=node(X);
    let a=pending(&n,"present and unplaced").unwrap();
    assert_eq!(n.page(&user(),intent_main()).messages[0].id,a);
    n.raw().execute_batch("DROP TABLE chat_unplaced").unwrap();
    let n=n.reopen();
    assert_eq!(count(&n.raw(),"message"),1);
    let got=n.page(&user(),intent_main());
    eprintln!("candidate table recreated; {} messages visible",got.messages.len());
    assert_eq!(got.messages.len(),1);
}
