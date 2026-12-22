//! The teamlead's test harness speaks the adapter the manager is not
//! using. The product starts both under real sidecars.
use serde_json::{Value, json};

pub fn answer(f: &Value, mut send: impl FnMut(&str)) -> Vec<Value> {
    let order = |text: &Value| {
        let text = text.as_str()?;
        let (head, body) = text.split_once("\n\n")?;
        let id = body.trim().strip_prefix("Send the question in ")?;
        (head.starts_with("[workriver] from the user · ") && head.contains(&format!(" --intent {id} "))).then(|| id.to_owned())
    };
    let result = |v: Value| json!({"id":f["id"], "result":v});
    match (f["method"].as_str(), f["type"].as_str()) {
        (Some("initialize"), _) => vec![result(json!({"userAgent":"test/1"}))],
        (Some("thread/start"), _) => vec![result(json!({"thread":{"id":"lead"},"model":"test"}))],
        (Some("turn/start"), _) => {
            if let Some(id) = order(&f["params"]["input"][0]["text"]) { send(&id) }
            let turn = json!({"id":format!("t{}", f["id"]), "status":"completed"});
            let item = json!({"threadId":"lead","turnId":turn["id"],"item":{"type":"agentMessage","id":turn["id"],"text":"Received"}});
            vec![result(json!({"turn":turn})),
                 json!({"method":"item/started","params":item}),
                 json!({"method":"item/completed","params":item}),
                 json!({"method":"turn/completed","params":{"threadId":"lead","turn":turn}})]
        }
        (_, Some("control_request")) => {
            let response = if f["request"]["subtype"] == "initialize" {
                json!({"claude_code_version":"2.1.354","current_permission_mode":"auto","session_state":"idle",
                    "models":[{"value":"default","resolvedModel":"claude-opus-5-5","supportsAutoMode":true}]})
            } else { json!({}) };
            vec![json!({"type":"control_response","response":{"subtype":"success","request_id":f["request_id"],"response":response}})]
        }
        (_, Some("user")) => {
            if let Some(id) = order(&f["message"]["content"]) { send(&id) }
            vec![json!({"type":"command_lifecycle","state":"started","command_uuid":f["uuid"]}),
                 json!({"type":"stream_event","event":{"type":"message_start","message":{"id":f["uuid"]}}}),
                 json!({"type":"stream_event","event":{"type":"content_block_start","index":0}}),
                 json!({"type":"assistant","message":{"content":[{"type":"text","text":"Received"}]}}),
                 json!({"type":"result","subtype":"success","is_error":false,"usage":{"input_tokens":1}})]
        }
        _ => Vec::new(),
    }
}

pub fn run() {
    use std::io::{self, BufRead};
    let cli = std::env::current_exe().unwrap().with_file_name("workriver");
    for line in io::stdin().lock().lines() {
        let frame = serde_json::from_str(&line.unwrap()).unwrap();
        for reply in answer(&frame, |intent| {
            let out = std::process::Command::new(&cli)
                .args(["chat","post","--intent",intent,"--to","manager","--text",crate::judge::question(4)])
                .output().unwrap();
            assert!(out.status.success(), "teamlead could not post");
        }) {
            println!("{reply}");
        }
    }
}
