//! A data service that answers as each case says, on a real socket, and a real directory.
use super::*;
use axum::body::to_bytes;
use crate::ids::Fresh;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const BYTES: &[u8] = b"the picture";

struct Rig { dir: tempfile::TempDir, agent: AgentId }

fn sha(bytes: &[u8]) -> String { hex(&Sha256::digest(bytes)) }

fn announced(sha256: &str, mime: &str, size: usize) -> Vec<u8> {
    format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nETag: \"{sha256}\"\r\nContent-Length: {size}\r\n\r\n").into_bytes()
}

fn whole(bytes: &[u8]) -> Vec<u8> { [announced(&sha(bytes), "image/png", bytes.len()), bytes.to_vec()].concat() }

/// The request, read whole: Linux resets a connection closed with some of it unread, and the
/// answer is lost with it.
async fn asked(s: &mut tokio::net::UnixStream) -> Vec<u8> {
    let mut asked = Vec::new();
    while !asked.ends_with(b"\r\n\r\n") { asked.push(s.read_u8().await.unwrap()); }
    asked
}

fn came(got: Result<PathBuf, Failed>) -> PathBuf {
    match got {
        Ok(path) => path,
        Err(Failed::Answer(a)) => panic!("refused: {}", a.status()),
        Err(Failed::Cut(e)) => panic!("cut: {e:?}"),
        Err(Failed::Kept(e)) => panic!("not kept: {e:?}"),
    }
}

impl Rig {
    fn new() -> Self { Self { dir: tempfile::tempdir().unwrap(), agent: AgentId::new() } }

    fn files(&self) -> PathBuf { self.dir.path().join("agents").join(self.agent.as_str()).join("files") }

    fn copy(&self) -> PathBuf { self.files().join(format!("{}.png", sha(BYTES))) }

    /// Everything in the agent's `files`.
    fn left(&self) -> Vec<String> {
        fs::read_dir(self.files()).map(|all| all.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()).unwrap_or_default()
    }

    /// `n` fetches at once, each answered with `answer`.
    async fn fetches(&self, answer: Vec<u8>, n: usize) -> Vec<Result<PathBuf, Failed>> {
        let socket = self.dir.path().join("s");
        let _ = fs::remove_file(&socket);
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let serve = async {
            for _ in 0..n {
                let (mut s, _) = listener.accept().await.unwrap();
                let answer = answer.clone();
                tokio::spawn(async move {
                    assert!(asked(&mut s).await.starts_with(b"GET /api/v1/read/api/outputs/x/files/1 HTTP/1.1\r\n"));
                    // One that has the copy already hangs up before the end.
                    let _ = s.write_all(&answer).await;
                });
            }
        };
        let (uri, token) = (Uri::from_static("/api/outputs/x/files/1"), Secret::sample());
        let one = || fetch(&socket, self.dir.path(), &self.agent, &uri, &token);
        tokio::join!(serve, futures_util::future::join_all((0..n).map(|_| one()))).1
    }

    async fn fetch(&self, answer: Vec<u8>) -> Result<PathBuf, Failed> { self.fetches(answer, 1).await.remove(0) }

    async fn cut(&self, answer: Vec<u8>) -> String {
        match self.fetch(answer).await { Err(Failed::Cut(e)) => e.to_string(), Ok(p) => panic!("{p:?}"), Err(_) => panic!("another failure") }
    }

    async fn not_kept(&self) {
        assert!(matches!(self.fetch(whole(BYTES)).await, Err(Failed::Kept(_))));
    }
}

fn mode(path: &Path) -> u32 { fs::symlink_metadata(path).unwrap().mode() & 0o777 }

#[tokio::test]
async fn a_copy_is_the_agents_alone_and_named_by_its_hash_and_type() {
    let r = Rig::new();
    let path = r.fetch(whole(BYTES)).await.ok().unwrap();
    assert_eq!((&path, fs::read(&path).unwrap().as_slice()), (&r.copy(), BYTES));
    assert_eq!([mode(&path), mode(&r.files()), mode(r.files().parent().unwrap())], [0o600, 0o700, 0o700]);
    // What someone named the type never reaches the path.
    for (mime, ends) in [("text/x-../../evil", ".txt"), ("application/../x", ".bin"), ("text/markdown", ".md"), ("image/jpeg", ".jpg")] {
        let path = r.fetch([announced(&sha(BYTES), mime, BYTES.len()), BYTES.to_vec()].concat()).await.ok().unwrap();
        assert_eq!(path, r.files().join(format!("{}{ends}", sha(BYTES))), "{mime}");
    }
}

#[tokio::test]
async fn what_did_not_arrive_whole_leaves_nothing() {
    let r = Rig::new();
    let (hash, n) = (sha(BYTES), BYTES.len());
    r.cut([announced(&hash, "image/png", n), BYTES[..4].to_vec()].concat()).await;
    r.cut([announced(&hash, "image/png", n - 1), BYTES.to_vec()].concat()).await;
    r.cut(announced(&hash, "image/png", n)).await;
    r.cut(Vec::new()).await;
    assert!(r.cut([announced(&sha(b"another"), "image/png", n), BYTES.to_vec()].concat()).await.contains("not the one announced"));
    for bad in ["", "../../../x", &hash.to_uppercase(), &hash[1..]] {
        assert!(r.cut([announced(bad, "image/png", n), BYTES.to_vec()].concat()).await.contains("without its hash"), "{bad}");
    }
    assert_eq!(r.left(), Vec::<String>::new());
}

/// The data service's refusal is passed on as it is, whatever copy is here.
#[tokio::test]
async fn a_refusal_is_not_answered_from_a_copy() {
    let r = Rig::new();
    r.fetch(whole(BYTES)).await.ok().unwrap();
    let Err(Failed::Answer(a)) = r.fetch(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\nno".to_vec()).await else { panic!("not refused") };
    assert_eq!((a.status(), &to_bytes(a.into_body(), 9).await.unwrap()[..]), (StatusCode::NOT_FOUND, &b"no"[..]));
}

#[tokio::test]
async fn a_copy_is_used_again_only_while_it_is_the_file() {
    let r = Rig::new();
    let path = r.fetch(whole(BYTES)).await.ok().unwrap();
    let inode = || fs::symlink_metadata(&path).unwrap().ino();
    let first = inode();
    // The head alone comes: the bytes are taken from the copy.
    assert_eq!(r.fetch(announced(&sha(BYTES), "image/png", BYTES.len())).await.ok().unwrap(), path);
    assert_eq!(inode(), first);
    let other = r.dir.path().join("other");
    let gone = || fs::remove_file(&path).unwrap();
    let cases: [(&str, &dyn Fn()); 6] = [
        ("as long, changed", &|| fs::write(&path, b"THE PICTURE").unwrap()),
        ("longer", &|| fs::write(&path, b"the picture and more").unwrap()),
        ("open to others", &|| fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap()),
        ("a link to the same bytes", &|| { gone(); fs::write(&other, BYTES).unwrap(); fs::set_permissions(&other, Permissions::from_mode(0o600)).unwrap(); symlink(&other, &path).unwrap() }),
        ("a second name of the same bytes", &|| { gone(); fs::hard_link(&other, &path).unwrap() }),
        ("a pipe", &|| {
            gone();
            let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
            // SAFETY: a NUL-terminated path.
            assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        }),
    ];
    for (what, change) in cases {
        change();
        assert_eq!(r.fetch(whole(BYTES)).await.ok().unwrap(), path, "{what}");
        let m = fs::symlink_metadata(&path).unwrap();
        assert!(m.is_file() && m.nlink() == 1 && mode(&path) == 0o600 && fs::read(&path).unwrap() == BYTES, "{what}");
    }
    assert_eq!(fs::read(&other).unwrap(), BYTES, "what a link led to is not written");
    assert_eq!(r.left().len(), 1);
}

#[tokio::test]
async fn links_and_directories_in_the_way_are_refused() {
    let r = Rig::new();
    fs::create_dir_all(r.copy().join("in the way")).unwrap();
    r.not_kept().await;
    assert_eq!(r.left(), [r.copy().file_name().unwrap().to_str().unwrap()], "no part of it is left");
    let elsewhere = tempfile::tempdir().unwrap();
    let home = r.files().parent().unwrap().to_owned();
    for dir in [r.files(), home.clone(), home.parent().unwrap().to_owned()] {
        fs::remove_dir_all(&dir).unwrap();
        symlink(elsewhere.path(), &dir).unwrap();
        r.not_kept().await;
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
    }
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn many_at_once_have_one_whole_copy() {
    let r = Rig::new();
    let bytes = vec![7; 1 << 20];
    for got in r.fetches(whole(&bytes), 12).await {
        assert_eq!(fs::read(got.ok().unwrap()).unwrap(), bytes);
    }
    assert_eq!(r.left().len(), 1);
}

/// A write that fails part way, as on a full disk: this test runs itself again where a file may
/// not grow past a few blocks.
#[test]
fn a_full_disk_leaves_nothing() {
    const AGAIN: &str = "WORKRIVER_TEST_SMALL_FILES";
    if std::env::var_os(AGAIN).is_none() {
        let name = std::thread::current().name().unwrap().to_owned();
        let out = std::process::Command::new("/bin/sh").args(["-c", "trap '' XFSZ; ulimit -f 8; exec \"$0\" --exact \"$1\""])
            .arg(std::env::current_exe().unwrap()).arg(name).env(AGAIN, "1").output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
        return
    }
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let r = Rig::new();
        assert!(matches!(r.fetch(whole(&vec![7; 1 << 20])).await, Err(Failed::Kept(_))));
        assert_eq!(r.left(), Vec::<String>::new());
    });
}

/// What has come is on disk before the rest has: it is not gathered in memory first.
#[tokio::test]
async fn a_file_is_written_as_it_comes() {
    let r = Rig::new();
    let bytes = vec![7; 1 << 20];
    let socket = r.dir.path().join("s");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let serve = async {
        let (mut s, _) = listener.accept().await.unwrap();
        asked(&mut s).await;
        s.write_all(&announced(&sha(&bytes), "image/png", bytes.len())).await.unwrap();
        s.write_all(&bytes[..1 << 19]).await.unwrap();
        let half = || r.left().iter().any(|n| n.starts_with(".tmp") && fs::metadata(r.files().join(n)).unwrap().len() == 1 << 19);
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while !half() { tokio::time::sleep(std::time::Duration::from_millis(10)).await }
        }).await.expect("the first half is on disk");
        s.write_all(&bytes[1 << 19..]).await.unwrap();
    };
    let (uri, token) = (Uri::from_static("/x"), Secret::sample());
    let (_, got) = tokio::join!(serve, fetch(&socket, r.dir.path(), &r.agent, &uri, &token));
    assert_eq!(fs::read(came(got)).unwrap(), bytes);
    assert_eq!(r.left().len(), 1);
}

/// The most memory this process has held, in bytes.
#[cfg(target_os = "linux")]
fn most_held() -> u64 {
    // Not getrusage's: that one counts what the process that started this one held.
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let most = status.lines().find_map(|l| l.strip_prefix("VmHWM:")).unwrap();
    most.trim().trim_end_matches(" kB").parse::<u64>().unwrap() * 1024
}

#[cfg(target_os = "macos")]
fn most_held() -> u64 {
    // SAFETY: a zeroed rusage is one, and getrusage only fills it.
    unsafe {
        let mut u: libc::rusage = std::mem::zeroed();
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, &mut u), 0);
        u.ru_maxrss as u64
    }
}

/// The largest file, fetched and then found again, in a process of its own: its size is not
/// held, neither time.
#[test]
fn a_large_file_is_not_held_in_memory() {
    const AGAIN: &str = "WORKRIVER_TEST_LARGE_FILE";
    const PART: [u8; 1 << 16] = [7; 1 << 16];
    const PARTS: usize = 512;
    if std::env::var_os(AGAIN).is_none() {
        let name = std::thread::current().name().unwrap().to_owned();
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &name]).env(AGAIN, "1").output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
        return
    }
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let r = Rig::new();
        r.fetch(whole(BYTES)).await.ok().unwrap();
        let socket = r.dir.path().join("large");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let mut hash = Sha256::new();
        for _ in 0..PARTS { hash.update(PART); }
        let head = announced(&hex(&hash.finalize()), "image/png", PARTS * PART.len());
        let before = most_held();
        let (uri, token) = (Uri::from_static("/x"), Secret::sample());
        for time in ["fetched", "found again"] {
            let serve = async {
                let (mut s, _) = listener.accept().await.unwrap();
                asked(&mut s).await;
                s.write_all(&head).await.unwrap();
                for _ in 0..PARTS { if s.write_all(&PART).await.is_err() { break } }
            };
            let (_, got) = tokio::join!(serve, fetch(&socket, r.dir.path(), &r.agent, &uri, &token));
            assert_eq!(fs::metadata(came(got)).unwrap().len() as usize, PARTS * PART.len());
            let grew = most_held() - before;
            assert!(grew < 8 << 20, "{time}: {grew} bytes more");
        }
    });
}
