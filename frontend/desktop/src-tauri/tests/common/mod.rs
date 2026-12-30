//! Drives the client's test build (feature `test-hooks`): the real executable, started with an
//! environment of the test's own (a temporary home, nothing of the user's), told what to do on
//! its standard input and read on its standard output (src/hooks.rs).
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The client's executable the window tests run: `WR_DESKTOP_EXE` when it names one, the
/// packaged application's (`<the .app>/Contents/MacOS/workriver-desktop`, built with the test
/// build's feature: client.md 4); else this build's own, for a run
/// during work. Each test says which on its standard error.
pub fn exe() -> PathBuf {
    let p = match std::env::var_os("WR_DESKTOP_EXE") {
        Some(p) => {
            let p = PathBuf::from(p);
            assert!(p.is_file(), "WR_DESKTOP_EXE names no file: {}", p.display());
            p
        }
        None => PathBuf::from(env!("CARGO_BIN_EXE_workriver-desktop")),
    };
    eprintln!("the client run: {}", p.display());
    p
}

/// One window test at a time in one run: they are timed, and share the screen.
pub fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A test's own account, as far as the client sees one: a home with a zsh profile that sets a
/// known prompt and nothing else, a directory for temporary files, and the name of the directory
/// in `/tmp` where this home's client is met by a second start (src/instance.rs).
pub struct Home {
    dir: tempfile::TempDir,
    pub instance: String,
}

impl Home {
    pub fn new() -> Home {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        std::fs::write(dir.path().join(".zshrc"), "PS1='wr$ '\nunsetopt PROMPT_SP\n").unwrap();
        std::fs::create_dir(dir.path().join("tmp")).unwrap();
        Home { dir, instance: format!("wr_test_{}_{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) }
    }

    /// A home whose client has `url` in its settings.
    pub fn with(url: &str) -> Home {
        let home = Home::new();
        std::fs::create_dir_all(home.settings().parent().unwrap()).unwrap();
        std::fs::write(home.settings(), json!({"url": url}).to_string()).unwrap();
        home
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// The client's settings (client.md 2).
    pub fn settings(&self) -> PathBuf {
        self.path().join("Library/Application Support/dev.workriver.desktop/settings.json")
    }

    /// The directory of this home's client's socket.
    pub fn socket_dir(&self) -> PathBuf {
        Path::new("/tmp").join(&self.instance)
    }

    /// The client's executable with the environment the Dock would give it, in this home, and
    /// nothing of the user's. CFFIXED_USER_HOME: the system's web view keeps its caches under the
    /// home the system names, not `HOME`; this names the test's own.
    pub fn command(&self) -> Command {
        let h = self.path();
        let mut c = Command::new(exe());
        c.env_clear().env("HOME", h).env("CFFIXED_USER_HOME", h).env("TMPDIR", h.join("tmp")).env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin").env("ZDOTDIR", h).env("HISTFILE", h.join(".zsh_history")).env("SHELL", "/bin/zsh").env("WR_TEST_INSTANCE", &self.instance);
        c
    }

    /// The client, started and answering, with `more` in its environment.
    pub fn client(&self, more: &[(&str, &str)]) -> Client {
        let mut c = self.command();
        c.envs(more.iter().copied());
        Client::start(c)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        // Made by this home's client, with nothing in it but its socket.
        let _ = std::fs::remove_file(self.socket_dir().join("client_si.sock"));
        let _ = std::fs::remove_dir(self.socket_dir());
    }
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
    /// Starts `command` and waits until it answers.
    pub fn start(mut command: Command) -> Client {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().expect("the client starts");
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

    /// What the client last said the window shows.
    pub fn shown(&self) -> Option<&Value> {
        self.seen.iter().rev().find(|v| v.get("shown").is_some())
    }

    /// Waits until what the window shows is `what` (`settings`, `page`), if it is not already, and
    /// until the settings' document, made anew each time they are shown, is there: WebKit drops a
    /// script given to a view before that.
    pub fn until_shows(&mut self, what: &str) -> Value {
        let shown = match self.shown().filter(|v| v["shown"] == what).cloned() {
            Some(v) => v,
            None => self.wait(|v| v["shown"] == what, Duration::from_secs(40)),
        };
        if what == "settings" {
            let since = self.seen.iter().rposition(|v| v.get("shown").is_some_and(|s| s != "settings")).unwrap_or(0);
            if !self.seen[since..].iter().any(|v| v["document"] == "settings") {
                self.wait(|v| v["document"] == "settings", Duration::from_secs(10));
            }
            // Its script has run: a click before that is no one's.
            assert!(until(Duration::from_secs(5), || self.eval("settings", "document.getElementById('title').textContent !== ''") == true));
        }
        shown
    }

    /// Everything said within `d` from now.
    pub fn during(&mut self, d: Duration) -> Vec<Value> {
        let from = self.seen.len();
        let _ = self.try_wait(|_| false, d);
        self.seen[from..].to_vec()
    }

    /// Captures the client's window alone (by its own process's window number) into `name` when
    /// `WR_SHOTS` names a directory and `WR_WINID` a program that prints a process's windows.
    pub fn shot(&self, name: &str) {
        let (Some(dir), Some(winid)) = (std::env::var_os("WR_SHOTS"), std::env::var_os("WR_WINID")) else { return };
        let out = Command::new(winid).arg(self.child.id().to_string()).output().unwrap();
        let id = String::from_utf8_lossy(&out.stdout).lines().find(|l| l.split_whitespace().nth(4) == Some("1") && l.split_whitespace().nth(1) == Some("0")).and_then(|l| l.split_whitespace().next().map(str::to_string));
        if let Some(id) = id {
            let s = Command::new("/usr/sbin/screencapture").args(["-x", "-o", &format!("-l{id}")]).arg(Path::new(&dir).join(name)).status().unwrap();
            assert!(s.success(), "screencapture");
        }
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

/// What a stand-in page service does with a connection.
#[derive(Clone, Copy, PartialEq)]
pub enum Answers {
    /// Its page, to everyone.
    All,
    /// The client's own ask alone: the page's load is cut off.
    AskAlone,
    /// The page, and not its code: cut off after the document.
    NoCode,
    /// The page's code after seven seconds.
    LateCode,
    /// Half of the page, of which the head says the whole length: cut off there.
    HalfPage,
    /// The page, and nothing at `/sign-in`: cut off before an answer.
    NoSignIn,
    /// `/sign-in` after 13 seconds, longer than a load has to begin.
    LateSignIn,
}

/// A page made as the page service's is: an empty `#root`, which its code fills.
pub const APP: &str = "<!doctype html><title>stand-in</title><div id=root></div><script type=module src=/code.js></script>";
/// As [`APP`], with no session: its code draws nothing and goes to `/sign-in`, which it draws.
pub const SIGNED_OUT: &str = "<!doctype html><title>signed out</title><div id=root></div><script type=module src=/code.js></script>";
/// The code of both, which draws a moment after it runs.
const CODE: &str = "if (document.title === 'signed out' && location.pathname !== '/sign-in') location.replace('/sign-in'); else setTimeout(() => { const p = document.createElement('p'); p.id = 'here'; p.textContent = 'the page'; document.getElementById('root').append(p) }, 500)";

/// A page service of the test's own on a port the system gave, which can be stopped and started
/// again on the same port, and what it was asked for.
pub struct Service {
    pub port: u16,
    state: Arc<ServiceState>,
    accepting: Option<std::thread::JoinHandle<()>>,
}

struct ServiceState {
    stopped: AtomicBool,
    answers: Mutex<Answers>,
    /// Each request's path, and whether the page's view made it (its user agent is a browser's).
    asked: Mutex<Vec<(String, bool)>>,
    page: String,
}

impl Service {
    pub fn start() -> Service {
        Service::with_page("<!doctype html><title>stand-in</title><p id=here>the page</p>")
    }

    pub fn with_page(page: &str) -> Service {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let state = Arc::new(ServiceState { stopped: AtomicBool::new(false), answers: Mutex::new(Answers::All), asked: Mutex::new(Vec::new()), page: page.to_string() });
        Service { port: l.local_addr().unwrap().port(), accepting: Some(serve(l, Arc::clone(&state))), state }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    pub fn answers(&self, a: Answers) {
        *self.state.answers.lock().unwrap() = a;
    }

    /// Nothing listens on the port from now on.
    pub fn stop(&mut self) {
        if let Some(t) = self.accepting.take() {
            self.state.stopped.store(true, Ordering::SeqCst);
            let _ = TcpStream::connect(("127.0.0.1", self.port));
            t.join().unwrap();
        }
    }

    /// Serves again on the same port.
    pub fn again(&mut self) {
        self.state.stopped.store(false, Ordering::SeqCst);
        self.accepting = Some(serve(TcpListener::bind(("127.0.0.1", self.port)).unwrap(), Arc::clone(&self.state)));
    }

    /// How often the page's view loaded the page, and how often the client itself asked.
    pub fn counts(&self) -> (usize, usize) {
        let asked = self.state.asked.lock().unwrap();
        let of = |page: bool| asked.iter().filter(|(p, by_page)| p == "/" && *by_page == page).count();
        (of(true), of(false))
    }

    /// How often `/sign-in` was asked for.
    pub fn sign_ins(&self) -> usize {
        self.state.asked.lock().unwrap().iter().filter(|(p, _)| p == "/sign-in").count()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(l: TcpListener, state: Arc<ServiceState>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for conn in l.incoming() {
            if state.stopped.load(Ordering::SeqCst) {
                return;
            }
            let (Ok(mut conn), state) = (conn, Arc::clone(&state)) else { continue };
            std::thread::spawn(move || {
                let mut r = BufReader::new(conn.try_clone().unwrap());
                let mut head = String::new();
                while r.read_line(&mut head).is_ok_and(|n| n > 2) {}
                let Some(path) = head.split_whitespace().nth(1).map(str::to_string) else { return };
                let by_page = head.contains("Mozilla/");
                state.asked.lock().unwrap().push((path.clone(), by_page));
                let (answers, code, sign_in) = (*state.answers.lock().unwrap(), path == "/code.js", path == "/sign-in");
                match answers {
                    Answers::AskAlone if by_page => return,
                    Answers::NoCode if code => return,
                    Answers::LateCode if code => std::thread::sleep(Duration::from_secs(7)),
                    Answers::NoSignIn if sign_in => return,
                    Answers::LateSignIn if sign_in => std::thread::sleep(Duration::from_secs(13)),
                    _ => {}
                }
                let (kind, body) = if code { ("text/javascript", CODE) } else { ("text/html", state.page.as_str()) };
                let sent = if answers == Answers::HalfPage && by_page { &body[..body.len() / 2] } else { body };
                let _ = write!(conn, "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncache-control: no-store\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{sent}", body.len());
            });
        }
    })
}

/// The real page service, on the test's own data and a port the system gave, with an account of
/// the test's: `WORKRIVER_NEXT_EXE`, built from the repository with `cargo build -p workriver
/// --features dev --bin workriver-next` once the page is built.
pub struct RealService {
    child: Child,
    dir: tempfile::TempDir,
    port: u16,
}

/// The account of a [`RealService`].
pub const ACCOUNT: (&str, &str) = ("tester", "a password of the test's own");

impl RealService {
    pub fn start() -> RealService {
        let exe = std::env::var_os("WORKRIVER_NEXT_EXE").expect("set WORKRIVER_NEXT_EXE to a built workriver-next");
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let command = |args: &[&str]| {
            let mut c = Command::new(&exe);
            c.args(args).arg("--data").arg(dir.path().join("data")).env_clear().env("PATH", "/usr/bin:/bin").env("HOME", dir.path()).stdin(Stdio::null()).stdout(Stdio::null());
            c
        };
        assert!(command(&["seed", "--profile", "empty", "--seed", "1"]).status().unwrap().success(), "seeded");
        let child = command(&["serve", "--port", &port.to_string()]).stderr(Stdio::null()).spawn().unwrap();
        let service = RealService { child, dir, port };
        let body = json!({"name": ACCOUNT.0, "password": ACCOUNT.1}).to_string();
        // The account is set through the service's own socket, as its command line does.
        assert!(until(Duration::from_secs(30), || {
            let Ok(mut s) = UnixStream::connect(service.dir.path().join("data/api.sock")) else { return false };
            let _ = write!(s, "POST /api/v1/account/password HTTP/1.1\r\nhost: x\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let mut answer = String::new();
            let _ = s.read_to_string(&mut answer);
            answer.starts_with("HTTP/1.1 200")
        }), "the account is set");
        assert!(until(Duration::from_secs(30), || TcpStream::connect(("127.0.0.1", port)).is_ok()), "it serves");
        service
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }
}

impl Drop for RealService {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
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

/// The arguments process `pid` (of this account) runs with, `argv[0]` first, as the kernel
/// keeps them (`KERN_PROCARGS2`; macOS gives no other process's environment there). `None` when
/// the kernel does not say.
pub fn arguments(pid: u32) -> Option<Vec<String>> {
    const CTL_KERN: i32 = 1;
    const KERN_PROCARGS2: i32 = 49;
    let mut mib = [CTL_KERN, KERN_PROCARGS2, pid as i32];
    let mut buf = vec![0u8; 1 << 20];
    let mut len = buf.len();
    // SAFETY: a read of the kernel's record into a buffer of `len` bytes.
    let r = unsafe { sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
    if r != 0 || len < 4 {
        return None;
    }
    let argc = i32::from_ne_bytes(buf[..4].try_into().ok()?) as usize;
    // The executable's path, then its padding, then the arguments.
    let rest = &buf[4..len];
    let exe_end = rest.iter().position(|b| *b == 0)?;
    Some(rest[exe_end..].split(|b| *b == 0).skip_while(|s| s.is_empty()).take(argc).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
}

/// The arguments of process `pid` once it runs a program whose `argv[0]` starts with `prefix`
/// (a spawn can answer before its child's exec: the pty library's child closes the descriptor
/// that would tell).
pub fn exec_of(pid: u32, prefix: &str) -> Vec<String> {
    let mut got = None;
    let ran = until(Duration::from_secs(10), || {
        got = arguments(pid);
        got.as_ref().is_some_and(|a| a.first().is_some_and(|a0| a0.starts_with(prefix)))
    });
    assert!(ran, "{pid} ran no program of {prefix:?}: {got:?}");
    got.unwrap()
}

/// A startup file that writes the environment the shell was given to `given-env` in its home, before
/// any profile could change it: as `.zshenv`, the first file of the user's that zsh reads (this
/// Mac has no `/etc/zshenv`); as `.bash_profile`, the first of a login bash.
pub const DUMP_ENV: &str = "env > \"$HOME/given-env\"\n";

/// What [`DUMP_ENV`] wrote in `home`, the variables a shell sets itself at its start set aside
/// (`PWD`, `OLDPWD`, `SHLVL`, `LOGNAME` when not given, and `_` of `env` itself; bash the same).
pub fn given_env(home: &Path, given_logname: bool) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(home.join("given-env")).unwrap();
    let mut v: Vec<(String, String)> = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| !["PWD", "OLDPWD", "SHLVL", "_"].contains(k) && (given_logname || *k != "LOGNAME"))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    v.sort();
    v
}

unsafe extern "C" {
    fn sysctl(name: *mut i32, namelen: u32, oldp: *mut std::ffi::c_void, oldlenp: *mut usize, newp: *mut std::ffi::c_void, newlen: usize) -> i32;
}

/// The account's login shell, from the system's user database.
pub fn account_shell() -> String {
    unsafe extern "C" {
        fn getuid() -> u32;
        fn getpwuid(uid: u32) -> *const Passwd;
    }
    #[repr(C)]
    struct Passwd {
        name: *const std::ffi::c_char,
        passwd: *const std::ffi::c_char,
        uid: u32,
        gid: u32,
        change: i64,
        class: *const std::ffi::c_char,
        gecos: *const std::ffi::c_char,
        dir: *const std::ffi::c_char,
        shell: *const std::ffi::c_char,
    }
    // SAFETY: the user database's entry of this account, read at once.
    unsafe { std::ffi::CStr::from_ptr((*getpwuid(getuid())).shell).to_string_lossy().into_owned() }
}
