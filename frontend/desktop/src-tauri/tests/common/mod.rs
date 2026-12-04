//! Drives the client's test build (feature `test-hooks`): the real executable, started with an
//! environment of the test's own (a temporary home, nothing of the user's), told what to do on
//! its standard input and read on its standard output (src/hooks.rs).
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The client's executable of this build.
pub fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_workriver-desktop"))
}

/// One window tests at a time: a second client would be a second start of the first.
pub fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A running client.
pub struct Client {
    pub child: Child,
    input: ChildStdin,
    lines: Receiver<Value>,
    /// Every line it wrote so far.
    pub seen: Vec<Value>,
}

impl Client {
    /// Starts the client with `env` alone (plus what the system needs to draw a window).
    pub fn start(home: &Path, env: &[(&str, &str)]) -> Client {
        Client::start_with(home, env, &[])
    }

    pub fn start_with(home: &Path, env: &[(&str, &str)], args: &[&str]) -> Client {
        let mut c = Command::new(exe());
        // CFFIXED_USER_HOME: the system's web view keeps its caches under the home the system
        // names, not `HOME`; this names the test's own.
        c.env_clear().env("HOME", home).env("CFFIXED_USER_HOME", home).env("TMPDIR", std::env::temp_dir()).env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin").args(args);
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().expect("the client starts");
        let input = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && tx.send(v).is_err()
                {
                    break;
                }
            }
        });
        let mut client = Client { child, input, lines, seen: Vec::new() };
        client.wait(|v| v.get("ready").is_some(), Duration::from_secs(30));
        client
    }

    /// Sends one line.
    pub fn send(&mut self, v: Value) {
        writeln!(self.input, "{v}").expect("the client reads");
        self.input.flush().unwrap();
    }

    /// The first line from now on for which `pred` holds, within `limit`.
    pub fn wait(&mut self, pred: impl Fn(&Value) -> bool, limit: Duration) -> Value {
        self.try_wait(pred, limit).unwrap_or_else(|| panic!("nothing of the kind came within {limit:?}; seen: {:#?}", self.seen))
    }

    pub fn try_wait(&mut self, pred: impl Fn(&Value) -> bool, limit: Duration) -> Option<Value> {
        let until = Instant::now() + limit;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(v) => {
                    self.seen.push(v.clone());
                    if pred(&v) {
                        return Some(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    /// The value of `js` in the view `label` (an error string if there is no such view).
    pub fn eval(&mut self, label: &str, js: &str) -> Value {
        self.send(json!({"eval": label, "js": js}));
        let l = label.to_string();
        let v = self.wait(move |v| v["evaled"] == l.as_str(), Duration::from_secs(10));
        if let Some(e) = v.get("error") { json!({"error": e}) } else { v["value"].clone() }
    }

    /// Quits as the menu's Quit does and waits for the process to end.
    pub fn quit(mut self) -> std::process::ExitStatus {
        self.send(json!({"quit": true}));
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s;
            }
            assert!(Instant::now() < until, "the client did not quit");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Writes an executable script `name` in `dir`.
pub fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// A login shell of the test's own in `dir`: as a profile would, it puts `path` first on PATH
/// and sets a variable of its own and one of workriver's, then runs the command it is given.
pub fn login_shell(dir: &Path, path: &[&Path]) -> PathBuf {
    let path: Vec<String> = path.iter().map(|p| p.display().to_string()).collect();
    script(dir, "login-sh", &format!("#!/bin/sh\n[ \"$1\" = -l ] || exit 9\nexport PATH={}:/usr/bin:/bin:/usr/sbin:/sbin\nexport SENTINEL=from-login\nexport WORKRIVER_FROM_PROFILE=1\nexec /bin/sh -c \"$3\"\n", path.join(":")))
}

/// A core of the test's own in `dir`, named as the core is: it writes each call (the command,
/// its `WORKRIVER_*` variables and `SENTINEL`) to `dir/calls` under a lock of its own (calls run at once), waits `dir/delay-<command>`
/// seconds when that file is there, answers `status` with `dir/status.sh` when there is one
/// (else `dir/status.json`) and `open` with `dir/open.txt`, and runs `dir/serve.sh` for `serve`.
pub fn fake_core(dir: &Path) -> PathBuf {
    std::fs::write(dir.join("status.json"), r#"{"serving":false,"address":null}"#).unwrap();
    std::fs::write(dir.join("open.txt"), "").unwrap();
    std::fs::write(dir.join("serve.sh"), "exit 0\n").unwrap();
    script(dir, "workriver-next", "#!/bin/sh\nd=\"$(dirname \"$0\")\"\nrec=\"$(printf 'call %s\\n' \"$1\"; env | grep '^WORKRIVER_' | sort; printf 'SENTINEL=%s\\nend' \"${SENTINEL-}\")\"\nuntil mkdir \"$d/calls.lock\" 2>/dev/null; do sleep 0.01; done\nprintf '%s\\n' \"$rec\" >> \"$d/calls\"\nrmdir \"$d/calls.lock\"\n[ -f \"$d/delay-$1\" ] && sleep \"$(cat \"$d/delay-$1\")\"\ncase \"$1\" in\n  status) if [ -f \"$d/status.sh\" ]; then exec /bin/sh \"$d/status.sh\"; fi; cat \"$d/status.json\" ;;\n  open) cat \"$d/open.txt\" ;;\n  serve) exec /bin/sh \"$d/serve.sh\" ;;\nesac\n")
}

/// The calls the fake core in `dir` received: each its command and the lines after it.
pub fn calls(dir: &Path) -> Vec<(String, Vec<String>)> {
    let text = std::fs::read_to_string(dir.join("calls")).unwrap_or_default();
    let mut out = Vec::new();
    let mut cur: Option<(String, Vec<String>)> = None;
    for line in text.lines() {
        if let Some(c) = line.strip_prefix("call ") {
            cur = Some((c.to_string(), Vec::new()));
        } else if line == "end" {
            out.extend(cur.take());
        } else if let Some((_, l)) = cur.as_mut() {
            l.push(line.to_string());
        }
    }
    out
}

/// The development executable the tests run as the core: `WORKRIVER_NEXT_EXE`, built from the
/// repository with `cargo build -p workriver --features dev --bin workriver-next`.
pub fn real_core() -> PathBuf {
    let p = std::env::var_os("WORKRIVER_NEXT_EXE").map(PathBuf::from).expect("set WORKRIVER_NEXT_EXE to a built workriver-next (cargo build -p workriver --features dev --bin workriver-next)");
    assert!(p.is_file(), "{} is not there", p.display());
    p
}

/// A directory with the real core alone in it, named as the core is, for a login shell's PATH.
pub fn real_core_dir(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(real_core(), bin.join("workriver-next")).unwrap();
    bin
}

/// A new data directory only this account may enter, as `serve` asks.
pub fn data_dir(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let d = dir.join("data");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
    d
}

/// The processes whose command line names `data`: the daemon on it and what it started.
pub fn processes_of(data: &Path) -> Vec<u32> {
    let out = Command::new("/usr/bin/pgrep").arg("-f").arg(data.as_os_str()).output().unwrap();
    String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().parse().ok()).collect()
}

/// Whether process `pid` is there.
pub fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 checks the process only.
    unsafe { libc_kill(pid as i32, 0) == 0 }
}

unsafe extern "C" {
    #[link_name = "kill"]
    fn libc_kill(pid: i32, sig: i32) -> i32;
}

/// Ends every process on `data` and waits for them: what the user's own stop of the service
/// would do. Tests end their daemons so; nothing of the user's is touched.
pub fn stop(data: &Path) {
    for sig in [15, 9] {
        for p in processes_of(data) {
            // SAFETY: a process found by its command line naming the test's own directory.
            unsafe {
                libc_kill(p as i32, sig);
            }
        }
        let until = Instant::now() + Duration::from_secs(5);
        while !processes_of(data).is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        if processes_of(data).is_empty() {
            return;
        }
    }
}

/// Ends the daemons of a test's directory when the test ends, passed or not.
pub struct Stops(pub PathBuf);

impl Drop for Stops {
    fn drop(&mut self) {
        stop(&self.0);
    }
}

/// The port the daemon on `data` serves, as `status` says.
pub fn serving_port(data: &Path) -> Option<u16> {
    let out = Command::new(real_core()).args(["status", "--data"]).arg(data).env_clear().env("PATH", "/usr/bin:/bin").output().ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    v["address"].as_str()?.trim_start_matches("http://127.0.0.1:").trim_end_matches('/').parse().ok()
}

/// Waits until `f` holds, within `limit`.
pub fn until(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let t = Instant::now() + limit;
    while Instant::now() < t {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    f()
}

/// `{"eval"…}` is answered with JSON; a string of it.
pub fn text(v: &Value) -> String {
    v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())
}
