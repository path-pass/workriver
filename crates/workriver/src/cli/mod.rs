//! Commands for an agent started on this machine.
pub(crate) mod client;
use serde_json::Value;
use crate::access::Secret;

#[derive(serde::Deserialize)]
struct Receipt {
    operation: String,
    generation: u32,
    size: i64,
    filenames: Vec<String>,
    outcome: Value,
    blocked: Option<String>,
}

pub fn kept(n: Option<i64>) -> Result<(),client::Failure> {
    let missing = || (2, "this command is for an agent workriver started; the user acts on the page".to_string());
    let token = std::env::var("WORKRIVER_TOKEN").ok().filter(|t| !t.is_empty()).ok_or_else(missing)?;
    let token = Secret::read(token).ok_or_else(client::ended)?;
    let port = std::env::var("WORKRIVER_PORT").ok().and_then(|s| s.parse().ok()).ok_or_else(missing)?;
    let get = |path: &str| client::request(port,&token,path,None);
    if let Some(n) = n {
        let row: Receipt = serde_json::from_value(get(&format!("/api/kept/{n}"))?).map_err(|_|client::failed())?;
        print!("{n} {} start {} {} bytes",row.operation,row.generation,row.size);
        for mut name in row.filenames {
            name.retain(|c| !c.is_control() && !matches!(c,'\u{2028}'|'\u{2029}'));
            print!(" {name:?}");
        }
        let result = &row.outcome;
        if let Some(reason) = result["refused"].as_str() {
            println!(" refused: {reason}");
        } else if let Some(value) = result.get("recorded") {
            print!(" recorded");
            fields(value);
            println!();
        } else {
            println!(" no answer yet. It may already be recorded.");
            if let Some(reason) = row.blocked { println!("{reason}"); }
        }
    } else {
        let mut after = 0;
        loop {
            let rows: Vec<(i64,String)> = serde_json::from_value(get(&format!("/api/kept?after={after}"))?).map_err(|_|client::failed())?;
            if rows.is_empty() { break }
            for (seq,operation) in rows {
                println!("{seq} {operation}");
                after = seq;
            }
        }
    }
    Ok(())
}

// The saved result is an id, a list of ids, a state or the fields of a receipt.
fn fields(value: &Value) {
    match value {
        Value::Null => {}
        Value::String(text) => print!(" {text}"),
        Value::Array(items) => items.iter().for_each(fields),
        Value::Object(items) => for (key,v) in items { print!(" {key}"); fields(v); },
        other => print!(" {other}"),
    }
}
