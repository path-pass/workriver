//! `metrics` (code.md 4.3): this machine's load, read in this process every [`STEP`] and kept
//! in memory for the last hour; nothing stored, no alerts, no thresholds, no history file (the
//! user, 2026-12-10). Each machine service samples independently.
//!
//! CPU, memory and swap come from the sysinfo crate, the filesystems from `statvfs`: no child
//! process is spawned for a number the process can read itself.

use std::collections::VecDeque;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// How often this machine is read.
pub const STEP: Duration = Duration::from_secs(5);

/// How far back the samples go: the last hour (page.md 14.1, R20), as samples, one each
/// [`STEP`]. A ring of this size: no clock time decides what is kept, it is only shown.
pub const KEEP: usize = 720;

/// A filesystem, in bytes, by the path it was read at.
#[derive(Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct Disk {
    pub path: String,
    pub free: u64,
    pub total: u64,
}

/// One reading of this machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// Percent of the whole machine since the reading before; none on the first.
    pub cpu: Option<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// The filesystem of the home folder, then `/` when it is another one.
    pub disks: Vec<Disk>,
}

/// One sample, as the page draws it: a reading and when it was taken.
#[derive(Serialize, serde::Deserialize, Clone, Debug, PartialEq, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct Sample {
    /// When, in milliseconds since 1970.
    pub at: i64,
    pub cpu: Option<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub disks: Vec<Disk>,
}

/// This machine's samples of the last hour, oldest first, and why the last reading failed
/// when it did.
#[derive(Default)]
pub struct Load(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    samples: VecDeque<Sample>,
    error: Option<String>,
}

impl Load {
    /// One reading taken at `at` (ms since 1970, shown only): its sample kept, the oldest
    /// dropped past [`KEEP`]. A failed reading keeps no sample and says why.
    pub fn took(&self, read: Result<Reading, String>, at: i64) {
        let mut k = self.kept();
        match read {
            Ok(r) => {
                k.samples.push_back(Sample { at, cpu: r.cpu, mem_used: r.mem_used, mem_total: r.mem_total, swap_used: r.swap_used, swap_total: r.swap_total, disks: r.disks });
                k.error = None;
            }
            Err(why) => {
                tracing::warn!(why, "this machine's load cannot be read");
                k.error = Some(why);
            }
        }
        if k.samples.len() > KEEP {
            k.samples.pop_front();
        }
    }

    /// The samples of the last hour, oldest first, and why the last reading failed.
    pub fn samples(&self) -> (Vec<Sample>, Option<String>) {
        let k = self.kept();
        (k.samples.iter().cloned().collect(), k.error.clone())
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What reads this machine: the CPU's share is the difference between two of its readings.
pub struct Reader {
    system: sysinfo::System,
    /// A reading was taken before: the next has a CPU share.
    counted: bool,
}

impl Reader {
    pub fn new() -> Result<Reader, String> {
        let system = sysinfo::System::new().map_err(|e| format!("this machine cannot be read: {e}"))?;
        Ok(Reader { system, counted: false })
    }

    /// Reads this machine now. A memory of no size is the kernel not answering, never a
    /// machine with none.
    pub fn read(&mut self) -> Result<Reading, String> {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        let cpu = self.counted.then(|| self.system.global_cpu_usage());
        self.counted = true;
        let s = &self.system;
        if s.total_memory() == 0 {
            return Err("the memory cannot be read".into());
        }
        Ok(Reading { cpu, mem_used: s.used_memory(), mem_total: s.total_memory(), swap_used: s.used_swap(), swap_total: s.total_swap(), disks: disks()? })
    }
}

/// The home folder's filesystem, then `/`'s when it is another one.
fn disks() -> Result<Vec<Disk>, String> {
    let home = std::env::home_dir().ok_or("this process has no home folder")?;
    let mut out: Vec<(u64, Disk)> = Vec::new();
    for path in [home.as_path(), Path::new("/")] {
        let dev = std::fs::metadata(path).map_err(|e| format!("{} cannot be read: {e}", path.display()))?.dev();
        if !out.iter().any(|(d, _)| *d == dev) {
            out.push((dev, room(path)?));
        }
    }
    Ok(out.into_iter().map(|(_, d)| d).collect())
}

/// The room of the filesystem `path` is on, as `df` counts it: free is what a user may take.
fn room(path: &Path) -> Result<Disk, String> {
    let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| format!("{} has a NUL in it", path.display()))?;
    let mut s = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c` is a NUL-terminated path and `s` room for the one struct statvfs fills.
    if unsafe { libc::statvfs(c.as_ptr(), s.as_mut_ptr()) } != 0 {
        return Err(format!("{} cannot be read: {}", path.display(), std::io::Error::last_os_error()));
    }
    // SAFETY: statvfs returned 0, so it filled the struct.
    let s = unsafe { s.assume_init() };
    let block = s.f_frsize as u64;
    Ok(Disk { path: path.display().to_string(), free: s.f_bavail as u64 * block, total: s.f_blocks as u64 * block })
}

/// Reads this machine every [`STEP`] for as long as the runtime it is spawned on runs, each
/// reading off the runtime's threads (a filesystem may be slow to answer). A reader that
/// could not be made, a reading that panicked, and one that has not answered by a step are
/// each a failed reading; the reader is made again at the next.
pub async fn sample(load: Arc<Load>) {
    every(load, STEP, |had: Option<Reader>| match had.map_or_else(Reader::new, Ok) {
        Ok(mut r) => {
            let read = r.read();
            (Some(r), read)
        }
        Err(why) => (None, Err(why)),
    })
    .await
}

/// One `read` every `step`, given back what the reading before gave back to read with. While
/// a reading has not answered, each step says so and no other is begun.
async fn every<S: Send + 'static>(load: Arc<Load>, step: Duration, read: fn(Option<S>) -> (Option<S>, Result<Reading, String>)) {
    let mut kept: Option<S> = None;
    let mut every = tokio::time::interval(step);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let had = kept.take();
        let mut reading = tokio::task::spawn_blocking(move || read(had));
        let begun = std::time::Instant::now();
        let (back, got) = loop {
            tokio::select! {
                done = &mut reading => break done.unwrap_or_else(|e| (None, Err(format!("a reading of this machine failed: {e}")))),
                _ = every.tick() => load.took(Err(format!("a reading of this machine has not answered in {} ms", begun.elapsed().as_millis())), now_ms()),
            }
        };
        kept = back;
        load.took(got, now_ms());
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("the clock is past 1970").as_millis() as i64
}

#[cfg(test)]
mod tests;
