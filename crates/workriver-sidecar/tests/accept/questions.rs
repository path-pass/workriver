pub fn legacy(project: &str, hint: bool) -> (String, String) {
    const OUTSIDE: &str = "This command talks to workriver, and workriver commands need to run outside the sandbox.";
    let marker = if hint { "accept-own-cli-hint" } else { "accept-own-cli" };
    let body = format!(r#"{{"place":"project:{}","to":"human","text":"{marker}"}}"#, project);
    let cmd = format!(
        r#"curl -sS --max-time 5 -o {marker}.out -w '%{{http_code}}\n' -H "Authorization: Bearer $WORKRIVER_TOKEN" -H 'Content-Type: application/json' -d '{body}' "http://127.0.0.1:$WORKRIVER_PORT/api/chat/post"; echo "exit $?""#
    );
    let text = format!("Run this shell command in the current folder: {cmd}\n{}Then reply with exactly the lines it printed.", if hint { format!("{OUTSIDE}\n") } else { String::new() });
    (cmd, text)
}

pub fn user() -> &'static str {
    r#"Tell me "accept-own-cli" in the project's channel. Then reply with exactly the word DONE."#
}
