//! Commands for an agent started on this machine.
pub(crate) mod client;
use serde_json::Value;
use crate::access::Secret;

pub fn kept(n: Option<i64>) -> anyhow::Result<()> {
    let port = std::env::var("WORKRIVER_PORT")?.parse()?;
    let token = std::env::var("WORKRIVER_TOKEN").ok().and_then(Secret::read).ok_or_else(|| anyhow::anyhow!("missing token"))?;
    if let Some(n) = n {
        let row = client::get(port,&token,&format!("/api/kept/{n}"))?;
        print!("{n} {} start {} {} bytes",row["operation"].as_str().unwrap(),row["generation"],row["size"]);
        for name in row["filenames"].as_array().unwrap() {
            let name: String = name.as_str().unwrap().chars().filter(|c| !c.is_control() && !matches!(c,'\u{2028}'|'\u{2029}')).collect();
            print!(" {name:?}");
        }
        let result = &row["outcome"];
        if let Some(reason) = result["refused"].as_str() {
            println!(" refused: {reason}");
        } else if let Some(value) = result.get("recorded") {
            print!(" recorded");
            fields(value);
            println!();
        } else {
            println!(" no answer yet. It may already be recorded.");
            if let Some(reason) = row["blocked"].as_str() { println!("{reason}"); }
        }
    } else {
        let mut after = 0;
        loop {
            let rows: Vec<(i64,String)> = serde_json::from_value(client::get(port,&token,&format!("/api/kept?after={after}"))?)?;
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
