//! Both development services, owned from spawn through cleanup.
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::{EXE, node};

pub struct Pair {
    pub child: Child,
    pub machine: Option<Child>,
    pub data: PathBuf,
    /// The machine's own.
    directory: PathBuf,
    pub port: u16,
    log: PathBuf,
    pub stdout: std::sync::mpsc::Receiver<String>,
    bound: bool,
    stopped: bool,
}

impl Pair {
    pub fn spawn(cmd: Command, data: &Path, log: &Path, deadline: Duration, mask: Option<libc::mode_t>) -> Result<Pair, String> {
        Self::start_pair(cmd, data, log, deadline, mask, data, false)
    }

    pub fn start_pair(cmd: Command, data: &Path, log: &Path, deadline: Duration, mask: Option<libc::mode_t>, directory: &Path, first: bool) -> Result<Pair, String> {
        Self::with_log(cmd, data, log, deadline, mask, directory, first, None)
    }

    pub fn with_log(mut cmd: Command, data: &Path, log: &Path, deadline: Duration, mask: Option<libc::mode_t>,
        directory: &Path, first: bool, lines: Option<std::sync::mpsc::Sender<String>>) -> Result<Pair, String> {
        let mut machine = Command::new(EXE);
        machine.args(["machine", "--data"]).arg(directory);
        for (key, value) in cmd.get_envs() {
            if let Some(v) = value { machine.env(key, v); } else { machine.env_remove(key); }
        }
        if let Some(mask) = mask {
            use std::os::unix::process::CommandExt;
            // SAFETY: umask is async-signal-safe and runs in the child only.
            unsafe { machine.pre_exec(move || { libc::umask(mask); Ok(()) }); }
        }
        let mut err = std::fs::File::create(log).unwrap();
        // One pipe preserves the order between both services. Drain it even while
        // the test is making a request, so neither service waits on the test.
        if let Some(lines) = lines {
            use std::io::Write;
            let (reader, writer) = std::io::pipe().unwrap();
            std::thread::spawn(move || {
                for line in BufReader::new(reader).lines() {
                    let line = line.unwrap();
                    writeln!(err, "{line}").unwrap();
                    let _ = lines.send(line);
                }
            });
            err = std::os::fd::OwnedFd::from(writer).into();
        }
        machine.stderr(err.try_clone().unwrap());
        let until = Instant::now() + deadline;
        let mut early = first.then(|| machine.spawn()).transpose().map_err(|e| e.to_string())?;
        if let Some(child) = &mut early {
            while !directory.join("agents/machine.sqlite").exists() {
                if child.try_wait().unwrap().is_some() { return Err(std::fs::read_to_string(log).unwrap()) }
                if Instant::now() >= until {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("the first machine did not open its command table".into());
                }
                std::thread::yield_now();
            }
            if data.join("workriver.sqlite").exists() {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the machine opened the data service's store".into());
            }
        }
        let child = cmd.stdout(Stdio::piped()).stderr(err).spawn().map_err(|e| {
            if let Some(child) = &mut early { let _ = child.kill(); let _ = child.wait(); }
            e.to_string()
        })?;
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s = Pair { child, machine: early, data: data.to_owned(), directory: directory.to_owned(), port: 0, log: log.to_owned(), stdout: rx, bound: false, stopped: false };
        let out = BufReader::new(s.child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                if tx.send(line).is_err() { break }
            }
        });
        loop {
            if let Ok(line) = s.stdout.recv_timeout(Duration::from_millis(50)) {
                if line.starts_with("serving ") {
                    s.port = line.rsplit(':').next().unwrap().parse().expect("serving names its address");
                    if s.machine.is_none() { s.machine = Some(machine.spawn().map_err(|e| e.to_string())?); }
                } else if line.starts_with("refused ") {
                    return Err(line);
                } else if let Some(id) = line.strip_prefix("bound ") {
                    assert_eq!(id, workriver::settings::read(data).unwrap().machine_id.as_str());
                    s.bound = true;
                }
            }
            for child in std::iter::once(&mut s.child).chain(s.machine.iter_mut()) {
                if let Some(status) = child.try_wait().unwrap() {
                    return Err(format!("{status}: {}", std::fs::read_to_string(log).unwrap()));
                }
            }
            // A machine that runs already may be bound before the service prints its address.
            if s.bound && s.port != 0 { return Ok(s) }
            assert!(Instant::now() < until, "services did not start in time: {}", s.log());
        }
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    pub fn stop(&mut self) -> Result<(), String> {
        if self.stopped { return Ok(()) }
        self.stopped = true;
        let end = workriver::dev::end_file(&self.data);
        // A refused second start must never end the first one's agents.
        if self.bound { let _ = std::fs::write(&end, b""); }
        for child in self.machine.iter_mut().chain(std::iter::once(&mut self.child)) {
            let _ = child.kill();
            let _ = child.wait();
        }
        if !self.bound { return Ok(()) }
        let deadline = Instant::now() + Duration::from_secs(20);
        let r = loop {
            let left = match node::procs::left(&self.data) {
                Ok(left) => left,
                Err(e) => break Err(e),
            };
            let open = self.port != 0 && node::reserve_again(self.port).is_err();
            if left.is_empty() && !open {
                break Ok(());
            }
            if Instant::now() >= deadline {
                break Err(format!("left after serve: {left:?}, listening on {}: {open}", self.port));
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let _ = std::fs::remove_file(&end);
        if r.is_ok() {
            node::released(&self.data, node::DATA_LOCKS);
            node::released(&self.directory, node::MACHINE_LOCK);
        }
        r
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        if let Err(e) = self.stop() {
            if !std::thread::panicking() { panic!("{e}") }
            eprintln!("{e}");
        }
    }
}
