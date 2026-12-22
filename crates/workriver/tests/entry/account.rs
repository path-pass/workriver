//! Account setup goes only to the data service. Until the switch the page still
//! exchanges a code, even after the account has a password.
use super::*;
use std::os::unix::net::UnixStream;
use workriver::store::rusqlite::Connection;

const PATH: &str = "/api/v1/account/password";
const PASSWORD: &str = "synthetic fixture phrase";

fn body() -> String {
    json!({"name": "case", "password": PASSWORD}).to_string()
}

fn setup(s: &Serve, content: &str, body: &str) -> Answer {
    let mut stream = UnixStream::connect(s.data.join("api.sock")).unwrap();
    write!(stream, "POST {PATH} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{content}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    parse(&response)
}

const JSON: &str = "Content-Type: application/json\r\n";

#[test]
fn password_requires_json() {
    let (_fx, s, token) = served();
    for content in ["", "Content-Type: text/plain\r\n", "Content-Type: application/jsonx\r\n",
        "Content-Type: application/json\r\nContent-Type: text/plain\r\n"] {
        assert_eq!(setup(&s, content, &body()).status, 415);
    }
    assert_eq!(get(s.port, "/api/session", &token).status, 200);
    assert_eq!(setup(&s, "Content-Type: application/json; charset=utf-8\r\n", &body()).status, 204);
}

#[test]
fn password_only_on_data_socket() {
    let (fx, s, token) = served();
    for port in [s.port, machine_port(&fx, &s)] {
        let answer = request(port, "POST", PATH, &[("Authorization", &format!("Bearer {token}"))], Some(&body()));
        assert!(matches!(answer.status, 404 | 405), "TCP returned {}", answer.status);
    }
    assert_eq!(get(s.port, "/api/session", &token).status, 200);
    let answer = setup(&s, JSON, &body());
    assert_eq!(answer.status, 204);
    assert!(answer.body.is_empty());
    assert_eq!(get(s.port, "/api/session", &token).status, 401);
    assert_ne!(request(s.port, "POST", "/api/sign-in", &[], Some(&body())).status, 200);
    assert_eq!(get(s.port, "/api/session", &session(&s)).status, 200);
}

#[test]
fn reset_rollback_keeps_sessions() {
    let (fx, s, _) = served();
    assert_eq!(setup(&s, JSON, &body()).status, 204);
    let db = Connection::open(s.data.join("workriver.sqlite")).unwrap();
    let hash = || db.query_row("SELECT password_hash FROM account", [], |r| r.get::<_, String>(0)).unwrap();
    let before = hash();
    let a = session(&s);
    let b = session(&s);
    let mut streams = [&a, &b].map(|id| Stream::open(s.port, id).ok().unwrap());
    for stream in &mut streams { stream.next(); }
    db.execute_batch("CREATE TRIGGER refuse_reset AFTER UPDATE OF ended_at ON token WHEN NEW.kind='session'
        BEGIN SELECT RAISE(ABORT, 'reset control'); END").unwrap();
    assert!(setup(&s, JSON, &body()).status >= 500);
    assert!(hash() == before);
    db.execute_batch("DROP TRIGGER refuse_reset").unwrap();
    assert_eq!(get(s.port, "/api/session", &a).status, 200);
    ok(post(s.port, &format!("/api/projects/{}/edit", fx.w.project.as_str()), &b, &json!({"title": "after rollback"})));
    for stream in &mut streams { stream.change("projects"); }
    assert_eq!(setup(&s, JSON, &body()).status, 204);
    assert!(hash() != before);
    for id in [&a, &b] { assert_eq!(get(s.port, "/api/session", id).status, 401); }
    for stream in &mut streams { assert!(ends(stream, Duration::from_secs(16))); }
}

#[test]
fn trace_contains_no_login_secrets() {
    let (_fx, s, token) = served();
    ok(post(s.port, "/api/sign-out", &token, &json!({})));
    let other = session(&s);
    let db = Connection::open(s.data.join("workriver.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER refuse_setup BEFORE INSERT ON account
        BEGIN SELECT RAISE(ABORT, 'logging control'); END").unwrap();
    let failed = setup(&s, JSON, &body());
    assert!(failed.status >= 500);
    db.execute_batch("DROP TRIGGER refuse_setup").unwrap();
    let bad = setup(&s, JSON, &format!(r#"{{"{PASSWORD}":1}}"#));
    assert_eq!(bad.status, 422);
    let short = setup(&s, JSON, &json!({"name": "case", "password": "sensitive"}).to_string());
    assert_eq!(short.status, 422);
    assert_eq!(setup(&s, JSON, &body()).status, 204);
    assert_eq!(setup(&s, JSON, &body()).status, 204);
    let log = s.log();
    assert!(log.contains("a request ended on a fault"));
    for text in [log, failed.body, bad.body, short.body] {
        for value in [PASSWORD, "sensitive", "$argon2", &token, &other, "Bearer "] {
            assert!(!text.contains(value), "login secret exposed");
        }
    }
}
