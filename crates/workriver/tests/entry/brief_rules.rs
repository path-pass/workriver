//! A project's rules as its agents read them: in the brief, each role its own texts (R18).
use super::*;
use super::roles::{both,resume};

const TEXTS: [(&str,&str,&str); 3] = [("everyone","ruleforall","hintforall"),("leads","ruleforleads","hintforleads"),
    ("manager","ruleformanager","hintformanager")];

fn save(s: &Serve, user: &str, project: &str, audience: &str, on: i64, text: &str) -> Value {
    ok(post(s.port,&format!("/api/projects/{project}/rules"),user,&json!({"audience":audience,"on":on,"text":text})))
}

fn propose(s: &Serve, manager: &str, project: &str, audience: &str, after: i64, text: &str) -> Value {
    ok(post(s.port,&format!("/api/projects/{project}/rules/propose"),manager,
        &json!({"audience":audience,"after":after,"text":text,"why":"It helps."})))
}

/// What a role may read is decided by its role alone. Each text and each suggestion has a word of
/// its own: a word that is found where it must not be is a text that reached the wrong agent.
#[test]
fn each_role_reads_its_own_texts_and_no_suggestion() {
    let mut second = None;
    let (mut fx,s,user) = serve_fx(Fx::with(|w,_,_| {
        let new = NewProject { title:"second".into(),manager:model("claude",None),lead:model("codex",None) };
        let project = projects::add_project(w.n.b,&w.here,&w.user,&workriver::agents::RoleRows(w.n.b),&new).unwrap();
        let manager = w.n.put_agent(Role::Manager,&project,None,&w.n.me,&new.manager);
        second = Some((project,manager));
    }));
    resume(&mut fx,&s,&user,false);
    resume(&mut fx,&s,&user,true);
    let (other,manager) = second.unwrap();
    let other_manager = settled(&s,&user,&manager.id,manager.generation);
    let p = fx.w.project.as_str();
    let rules = |token: &str| both(&fx,&s,token).0["rules"].clone();
    let none = |a: &str| json!({"audience":a,"version":0,"text":"","after":0});

    // Never any in force: the manager is told how to suggest one, the others nothing.
    assert_eq!(rules(&fx.manager),json!([none("everyone"),none("leads"),none("manager")]));
    for token in [&fx.teamlead,&fx.worker,&fx.blind] { assert_eq!(rules(token),Value::Null); }

    save(&s,&user,other.as_str(),"everyone",0,"ruleelsewhere");
    let mut waits = Vec::new();
    for (a,rule,hint) in TEXTS {
        save(&s,&user,p,a,0,rule);
        waits.push(propose(&s,&fx.manager,p,a,1,hint)["message"].as_str().unwrap().to_owned());
    }
    let words: Vec<_> = TEXTS.iter().flat_map(|(_,rule,hint)| [*rule,*hint]).chain(["ruleelsewhere"]).collect();
    let only = |token: &str,mine: &[&str]| {
        let (b,text) = both(&fx,&s,token);
        let raw = b.to_string();
        for word in &words {
            assert_eq!(raw.contains(word),mine.contains(word),"{word} in the answer: {raw}");
            assert!(!text.contains(word) || mine.contains(word),"{word} in print: {text}");
        }
        (b,text)
    };
    let told = |n: usize| json!({"audience":TEXTS[n].0,"version":1,"text":TEXTS[n].1});
    let managers = |n: usize| { let mut r = told(n); r["after"] = json!(2); r["suggestion"] = json!(waits[n]); r };
    let [all,leads,own] = TEXTS.map(|t| t.1);
    assert_eq!(only(&fx.manager,&[all,leads,own]).0["rules"],json!([managers(0),managers(1),managers(2)]));
    assert_eq!(only(&fx.worker,&[all]).0["rules"],json!([told(0)]));
    let (lead,text) = only(&fx.teamlead,&[all,leads]);
    assert_eq!(lead["rules"],json!([told(0),told(1)]));
    // That a suggestion waits is the user's and the manager's to know.
    for message in &waits { assert!(!lead.to_string().contains(message) && !text.contains(message)); }
    let mut theirs = none("everyone");
    (theirs["version"],theirs["text"],theirs["after"]) = (json!(1),json!("ruleelsewhere"),json!(1));
    assert_eq!(only(&other_manager,&["ruleelsewhere"]).0["rules"],json!([theirs,none("leads"),none("manager")]));

    // A blind worker reads none, before its delivery and after.
    let task = |op: &str,data: Value| ok(post(s.port,&format!("/api/tasks/{}/{op}",fx.blind_task),&fx.blind,&data));
    for delivered in [false,true] {
        if delivered {
            task("start",json!({}));
            task("deliver",json!({"note":"done","reviewed_sha":sha("sha"),"findings":[]}));
        }
        let (b,text) = only(&fx.blind,&[]);
        assert!(b.get("rules").is_none() && !text.to_lowercase().contains("rules"),"{text}");
    }

    // The notices of these changes are in the intent's channel, which every worker but a blind one reads.
    let channel = format!("/api/chat?place=intent:{}&limit=200",fx.team.intent);
    for token in [&fx.teamlead,&fx.worker] {
        let read = ok(get(s.port,&channel,token)).to_string();
        assert!(read.contains("The user changed this project's rules for running the work"),"{read}");
        for word in &words { assert!(!read.contains(word),"{word}: {read}"); }
        assert_eq!(get(s.port,&format!("/api/chat?place=project:{p}"),token).status,403);
    }
    assert_eq!(get(s.port,&channel,&fx.blind).status,403);

    // Taken away: who reads a text is told that the earlier one ended, and nobody else.
    for (a,_,_) in TEXTS { save(&s,&user,p,a,1,""); }
    let gone = |n: usize| json!({"audience":TEXTS[n].0,"version":3,"text":""});
    let managers = |n: usize| { let mut r = gone(n); r["after"] = json!(3); r };
    assert_eq!(only(&fx.manager,&[]).0["rules"],json!([managers(0),managers(1),managers(2)]));
    assert_eq!(only(&fx.teamlead,&[]).0["rules"],json!([gone(0),gone(1)]));
    assert_eq!(only(&fx.worker,&[]).0["rules"],json!([gone(0)]));
    assert!(only(&fx.blind,&[]).0.get("rules").is_none());
}
