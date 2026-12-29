// The mirror of a repository: a bare repository at the data service that holds, for each line,
// where its branch is and where that meets its base. A machine looks at a repository's place and
// pushes what it found; the data service makes the mirror and reads it.
//
// **One ref a line**, at a commit written here that names both ends (a *pair*): a reader gets
// the two from one lookup, and one id says whether either moved. Git does the transfer, and its
// lease refuses a push made from an older state.
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{PipeReader, PipeWriter};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::runner;

/// How long each git of a look and of a mirror's read may take.
pub const LOOK_LIMIT: Duration = Duration::from_secs(30);
/// How long a push may take: the new commits of one line, some hundreds of milliseconds.
pub const PUSH_LIMIT: Duration = Duration::from_secs(5 * 60);
/// And one to a mirror that holds nothing yet: it sends the repository's whole history, and one
/// that is ended begins again from nothing.
pub const FIRST_PUSH_LIMIT: Duration = Duration::from_secs(60 * 60);

/// A repository's object format. A mirror takes only its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Sha1,
    Sha256,
}

/// Why something of a mirror could not be done, for a person to read in their own language.
/// Only `Refused` and `Other` hold git's own text: bounded, on one line, with no path in it, and
/// still another machine's text, never put into a message to an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Reason {
    /// The directory the mirrors are in is not there. It is never made here.
    NoRoot,
    /// There is no mirror at that path.
    NoMirror,
    /// The mirror is of the other object format.
    OtherFormat,
    /// The line's base names no commit in the repository.
    NoBase,
    /// The repository lacks objects its partial clone left at the remote.
    Partial,
    /// A ref that is there and cannot be read: a branch, an upstream, or a line's in the mirror.
    BrokenRef,
    /// A configuration file git cannot read as one.
    BadConfig,
    /// The file that says where a clone's history is cut is not one.
    BadCut,
    /// What is in the mirror's place is not a mirror as [`make`] makes one: another repository
    /// inside it, other settings, a link. It is not used, and never replaced.
    NotOurs,
    /// Another git holds the line's ref in the mirror, or one that was killed left its lock. If
    /// it stays, a person removes `<ref>.lock` in the mirror once no git writes there: nothing of
    /// workriver does, for its age says nothing.
    Locked,
    TimedOut,
    NoGit,
    GitTooOld { found: String, required: String },
    /// Git would not take the push, in its own words.
    Refused { detail: String },
    Other { detail: String },
}

/// A line as its row defines it. A line with no base is read against the repository's `HEAD`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Definition {
    pub branch: String,
    pub base: Option<String>,
}

/// Both ends of a line's change, as full commit ids, and the definition they were found by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub head: String,
    /// Where the branch meets its base; none when they share no history.
    pub base: Option<String>,
    pub of: Definition,
}

/// A pair in a mirror and its id: the value the line's ref has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub id: String,
    pub pair: Pair,
}

/// What a mirror holds for a line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    Nothing,
    Pair(Held),
    /// The line's ref is there and is not a pair as [`push`] writes one. `id` is its value, which
    /// a push must still name to replace it.
    Unreadable { id: String },
}

/// What a look found of one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// The branch is not made yet, or is gone: nothing to push, and no failure.
    NoBranch,
    Pair(Pair),
    Failed(Reason),
}

/// One look at a repository's place: its format, and each line asked for, in the order asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub format: Format,
    pub lines: Vec<Seen>,
}

/// What became of a push.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pushed {
    /// The mirror holds the pair; its id is what the next push of the line expects.
    Done { id: String },
    /// The line's ref is not what was expected: someone else moved it. Nothing changed.
    Stale,
    /// Nothing changed, for this reason ([`Reason::NoMirror`] among them).
    Failed(Reason),
    /// Git was ended or said nothing of the ref: whether the mirror moved is not known.
    Unknown(Reason),
}

/// Where the lines' refs are, one each: outside `refs/heads`, so no branch of anyone's.
const LINES: &str = "refs/workriver/lines/";
/// The most a pair's commit may have; git says the size before the content is asked for.
const PAIR_MOST: usize = 8 << 10;
/// The most of git's own words that is passed on, in characters.
const DETAIL_MOST: usize = 200;
/// The receiving side, kept from its account's configuration by the command itself, in English.
const RECEIVE: &str = "env LC_ALL=C GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git-receive-pack";

/// A mirror's settings, besides what `git init` writes. No earlier pair is ever forgotten, so a
/// commit that was rewritten stays readable; a shallow clone's push is taken; no hook file is run
/// (one a configuration names is kept out by reading no account's configuration).
const MIRROR: &[(&str, &str, &str)] = &[
    ("core", "logAllRefUpdates", "always"),
    ("core", "hooksPath", "/dev/null"),
    ("gc", "reflogExpire", "never"),
    ("gc", "reflogExpireUnreachable", "never"),
    ("receive", "shallowUpdate", "true"),
];
/// The settings a repository of ours may have besides: those `git init` writes, on some system or
/// in some version. **Anything else and it is not used**: a list of what could start a program or
/// lead elsewhere would never be complete.
const INIT: &[&str] = &["core.repositoryformatversion", "core.filemode", "core.bare", "core.ignorecase", "core.precomposeunicode", "core.symlinks", "extensions.objectformat", "extensions.refstorage"];
/// What git takes in a directory to go on elsewhere, or to read more settings: never ours.
const ELSEWHERE: &[&str] = &[".git", "commondir", "config.worktree", "objects/info/alternates"];
/// The most a file that says where a history is cut may have: some 100,000 commits.
const CUT_MOST: u64 = 4 << 20;
/// The settings of the directory a machine pushes from.
const OWN: &[(&str, &str, &str)] = &[("core", "hooksPath", "/dev/null")];
/// How the name of a directory of ours begins until it is whole. **Nothing is ever taken away
/// here**, so one that was not finished stays, and says by its name what it is.
const UNFINISHED: &str = ".unfinished-";
/// How many of one name there may be: a crash or two stop nothing, and a cause that stays does not
/// fill the disk.
const UNFINISHED_MOST: u32 = 3;

/// Makes the mirror `<root>/<id>.git` of `format`, empty. `root` is an absolute path of a
/// directory that is there; nothing above the mirror is ever made. One that is there
/// already is left as it is: `OtherFormat` when it is not of `format`, `NotOurs` when it is no
/// mirror as this makes one. **One call at a time per
/// `id`**: the caller sees to it.
pub fn make(root: &Path, id: &str, format: Format) -> Result<(), Reason> {
    if !root.is_absolute() || !root.is_dir() {
        return Err(Reason::NoRoot);
    }
    named(id)?;
    let mirror = root.join(format!("{id}.git"));
    match format_of(&mirror) {
        Ok(of) if of == format => return Ok(()),
        Ok(_) => return Err(Reason::OtherFormat),
        Err(Reason::NoMirror) => {}
        Err(why) => return Err(why),
    }
    made(&mirror, format, MIRROR, None)
}

/// The format of the mirror at `mirror`: `NoMirror` when none is there, `NotOurs` when what is
/// there is not as [`make`] left it.
pub fn format_of(mirror: &Path) -> Result<Format, Reason> {
    there(mirror)?;
    as_made(mirror, MIRROR)
}

/// Where each of `lines` is in the repository at `place`. An error is of the whole place.
/// Nothing is written there and no program its configuration names is started.
pub fn look(place: &Path, lines: &[Definition]) -> Result<Look, Reason> {
    look_within(place, lines, LOOK_LIMIT)
}

fn look_within(place: &Path, lines: &[Definition], limit: Duration) -> Result<Look, Reason> {
    let ask = |args: &[&str], ok: &[i32]| run(runner::command(place, args), b"", limit, ok);
    let format = format_named(&ask(&["rev-parse", "--show-object-format"], &[])?.stdout)?;
    // Every branch at once, and a line's looked up by its whole name: no name is a pattern.
    let refs = ask(&["for-each-ref", "--format=%(objectname) %(refname) %(upstream)", "refs/heads"], &[])?.stdout;
    let refs: HashMap<&str, (&str, &str)> = refs
        .split(|b| *b == b'\n')
        .filter_map(|l| {
            let (id, names) = std::str::from_utf8(l).ok()?.split_once(' ')?;
            let (name, upstream) = names.split_once(' ')?;
            Some((name, (id, upstream)))
        })
        .collect();
    // Git leaves one that is broken out of its list, or says it is not there, with at most a
    // warning. **So one that is not to be had is asked for by itself.**
    let absent = |name: &str| match ask(&["show-ref", "--exists", "--", name], &[1, 2])?.status.code() {
        Some(2) => Ok(()),
        _ => Err(Reason::BrokenRef),
    };
    let mut bases: HashMap<&str, Result<Vec<String>, Reason>> = HashMap::new();
    let mut seen = vec![];
    for of in lines {
        let name = format!("refs/heads/{}", of.branch);
        let Some((head, _)) = refs.get(name.as_str()) else {
            // What is no ref's name is no branch's either, and git would not look for it.
            let whole = !name.contains(|c: char| c.is_control()) && !name.contains("..");
            seen.push(match if whole { absent(&name) } else { Ok(()) } {
                Ok(()) => Seen::NoBranch,
                Err(Reason::TimedOut) => return Err(Reason::TimedOut),
                Err(why) => Seen::Failed(why),
            });
            continue;
        };
        let base = of.base.as_deref().unwrap_or("HEAD");
        let found = bases.entry(base).or_insert_with(|| base_ids(&ask, &absent, &refs, base)).clone().and_then(|ids| {
            // As `git diff base...branch` takes it, and with an upstream, of the base and it merged:
            // a branch made from a newer `origin/main` than the local `main` has none of its commits.
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let met = ask(&[&["merge-base", "--end-of-options", head][..], &ids].concat(), &[1])?;
            Ok(Pair { head: head.to_string(), base: Some(text(&met.stdout)).filter(|b| !b.is_empty()), of: of.clone() })
        });
        seen.push(match found {
            Ok(pair) => Seen::Pair(pair),
            // A place that does not answer is not asked again for each further line.
            Err(Reason::TimedOut) => return Err(Reason::TimedOut),
            Err(why) => Seen::Failed(why),
        });
    }
    Ok(Look { format, lines: seen })
}

/// Whether the commit `old` is in the history of `new` in the repository at `place`. One that is
/// not there is in none.
pub fn within(place: &Path, old: &str, new: &str) -> Result<bool, Reason> {
    let ask = |args: &[&str]| run(runner::command(place, args), b"", LOOK_LIMIT, &[1]).map(|out| out.status.success());
    Ok(ask(&["cat-file", "-e", "--end-of-options", old])? && ask(&["merge-base", "--is-ancestor", "--end-of-options", old, new])?)
}

/// The commit `base` names, and its upstream's when it has one. **An upstream that cannot be read
/// is a failure**, never taken for a base without one: the change would be another.
fn base_ids(ask: &dyn Fn(&[&str], &[i32]) -> Result<Output, Reason>, absent: &dyn Fn(&str) -> Result<(), Reason>, refs: &HashMap<&str, (&str, &str)>, base: &str) -> Result<Vec<String>, Reason> {
    let named = |rev: String| {
        let out = ask(&["rev-parse", "--verify", "--quiet", "--end-of-options", &rev], &[1])?;
        // An empty ref is given as a null id.
        let id = Some(text(&out.stdout)).filter(|id| !id.bytes().all(|b| b == b'0'));
        Ok((id, String::from_utf8_lossy(&out.stderr).contains("broken ref")))
    };
    let id = match named(format!("{base}^{{commit}}"))? {
        (Some(id), _) => id,
        (None, broken) => return Err(if broken { Reason::BrokenRef } else { Reason::NoBase }),
    };
    let (upstream, _) = named(format!("{base}@{{upstream}}"))?;
    if upstream.is_none() {
        // Named by the branch and not to be had: gone, or there and not readable. Git's warning
        // does not say: it gives none for a file it may not open, and others for other things.
        // **The branch is the one git takes the upstream of**: by its own name, whatever it
        // points to and whatever else is called so. Any other spelling has none.
        let branch = match base {
            "HEAD" | "@" => text(&ask(&["symbolic-ref", "--quiet", "HEAD"], &[1])?.stdout),
            _ => format!("refs/heads/{base}"),
        };
        if let Some((_, name)) = refs.get(branch.as_str()).filter(|(_, name)| !name.is_empty()) {
            absent(name)?;
        }
    }
    Ok([id].into_iter().chain(upstream).collect())
}

/// The mirrors of a data service on another computer, over ssh. **Name, command and a push's path
/// are the caller's to check**: shells read them, here and there.
pub struct Far {
    name: String,
    ssh: String,
    /// No push outlives its writing end.
    tie: (PipeReader, Mutex<Option<PipeWriter>>),
}

impl Far {
    pub fn new(name: String, ssh: String) -> std::io::Result<Far> {
        let (read, write) = std::io::pipe()?;
        Ok(Far { name, ssh, tie: (read, Mutex::new(Some(write))) })
    }

    /// Ends the pushes under way, as the end of this process does.
    pub fn end(&self) {
        self.tie.1.lock().unwrap().take();
    }

    /// [`push`] to `mirror` over there, where the ref cannot be asked: a refusal is `Unknown`.
    #[allow(clippy::too_many_arguments)]
    pub fn push(&self, own: &Path, place: &Path, mirror: &Path, line: &str, pair: &Pair, expected: Option<&str>, limit: Duration) -> Pushed {
        send(Some(self), own, place, mirror, line, pair, expected, limit)
    }
}

/// Pushes `pair` of the repository at `place` as line `line`'s into `mirror`, if the line's ref
/// there is `expected` now (none: the line has no ref yet). `own` is where a git directory of
/// workriver's own for this repository is, or is made ([`kept`]). **It is kept between pushes**:
/// with a new one git sends the whole history again. The directory it is in is there. The push
/// itself is ended after `limit`. One push at a time per `own`.
pub fn push(own: &Path, place: &Path, mirror: &Path, line: &str, pair: &Pair, expected: Option<&str>, limit: Duration) -> Pushed {
    send(None, own, place, mirror, line, pair, expected, limit)
}

#[allow(clippy::too_many_arguments)]
fn send(far: Option<&Far>, own: &Path, place: &Path, mirror: &Path, line: &str, pair: &Pair, expected: Option<&str>, limit: Duration) -> Pushed {
    let ready = || -> Result<(String, PathBuf, PathBuf, Option<String>), Reason> {
        named(line)?;
        let (format, objects, common, cut) = borrowed(place)?;
        // Whatever the paths look like.
        if far.is_none() && same(mirror, &common) {
            return Err(other("the repository and its copy are one"));
        }
        if far.is_none() && format_of(mirror)? != format {
            return Err(Reason::OtherFormat);
        }
        if ![Some(pair.head.as_str()), pair.base.as_deref(), expected].into_iter().flatten().all(|id| is_id(id, format)) {
            return Err(other("not a commit's full id"));
        }
        let commit = written(pair, format);
        if commit.len() > PAIR_MOST {
            return Err(other("the line's names are too long"));
        }
        let own = kept(own, &common, format, cut.as_deref())?;
        let id = run(git(&own, &["hash-object", "-t", "commit", "-w", "--stdin"]), commit.as_bytes(), LOOK_LIMIT, &[])?;
        let id = text(&id.stdout);
        let refs = expected.map_or(Ok(None), |old| replaced(&own, &objects, old, &id))?;
        Ok((id, objects, own, refs))
    };
    let (id, objects, own, refs) = match ready() {
        Ok(ready) => ready,
        Err(why) => return Pushed::Failed(why),
    };
    // The ref goes from the expected value to the new one or not at all: git compares it before
    // it sends and again under the ref's lock. Only the one transport is allowed.
    let name = format!("{LINES}{line}");
    let lease = format!("--force-with-lease={name}:{}", expected.unwrap_or_default());
    let receive = format!("--receive-pack={RECEIVE}");
    let by = if far.is_some() { "protocol.ssh.allow=always" } else { "protocol.file.allow=always" };
    let words = if refs.is_some() { &runner::GIT.replace(" --no-replace-objects", "") } else { runner::GIT };
    let mut cmd = git_by(words, &own, &["-c", "protocol.allow=never", "-c", by, "push", "--porcelain", "--no-verify", &lease, &receive, "--"]);
    let mut to = far.map_or_else(OsString::new, |far| format!("{}:", far.name).into());
    to.push(mirror);
    cmd.arg(to).arg(format!("{id}:{name}"));
    if far.is_some() { cmd = runner::tied(&cmd) }
    cmd.envs(refs.map(|refs| ("GIT_REPLACE_REF_BASE", refs)));
    runner::isolate(cmd.env("GIT_ALTERNATE_OBJECT_DIRECTORIES", quoted(&objects)).envs(far.map(|far| ("GIT_SSH_COMMAND", &far.ssh))));
    let ran = match far {
        None => runner::run_within(cmd, b"", limit),
        Some(far) => far.tie.0.try_clone().and_then(|tie| runner::run_tied(cmd, tie, limit)),
    };
    let out = match ended(ran, &[1, 128]) {
        Ok(out) => out,
        Err(Reason::NoGit) => return Pushed::Failed(Reason::NoGit),
        Err(why) => return Pushed::Unknown(why),
    };
    // `--porcelain`: a line for the ref, `flag TAB from:to TAB summary`.
    let said = String::from_utf8_lossy(&out.stdout);
    let status = said.lines().find_map(|l| {
        let mut fields = l.splitn(3, '\t');
        let (flag, refs, summary) = (fields.next()?, fields.next()?, fields.next()?);
        refs.ends_with(&format!(":{name}")).then_some((flag, summary))
    });
    match status {
        Some((" " | "+" | "*" | "=", _)) => Pushed::Done { id },
        Some(("!", "[rejected] (stale info)")) => Pushed::Stale,
        // The receiver refused it. Git's words for a ref that moved meanwhile differ from one
        // version to the next, and one spelling is also a fault's; so the ref itself is asked.
        Some(("!", summary)) if summary.starts_with("[remote rejected]") => match far.is_none().then(|| value(mirror, line)) {
            Some(Ok(now)) if now.as_deref() == Some(id.as_str()) => Pushed::Done { id },
            Some(Ok(now)) if now.as_deref() != expected => Pushed::Stale,
            _ if String::from_utf8_lossy(&out.stderr).contains(".lock': File exists") => Pushed::Failed(Reason::Locked),
            // Git 2.52 says no more of a lock than this, and the same of a new line that another made first.
            asked if summary.ends_with("(reference already exists)") && (expected.is_some() || matches!(asked, Some(Ok(_)))) => Pushed::Failed(Reason::Locked),
            _ if is_partial(&objects) && summary.contains("unpacker error") => Pushed::Failed(Reason::Partial),
            asked => {
                let why = Reason::Refused { detail: clean(summary.trim_start_matches("[remote rejected]").trim().trim_start_matches('(').trim_end_matches(')')) };
                if asked.is_some() { Pushed::Failed(why) } else { Pushed::Unknown(why) }
            }
        },
        _ if far.is_some() => match why_it_went(&out.stderr) {
            why if why.ends_with("' does not appear to be a git repository") => Pushed::Failed(Reason::NoMirror),
            why => Pushed::Unknown(other(&why)),
        },
        _ => match format_of(mirror) {
            Err(why @ (Reason::NoMirror | Reason::NoRoot | Reason::NotOurs)) => Pushed::Failed(why),
            _ => Pushed::Unknown(other(&first_words(&out.stderr))),
        },
    }
}

/// What `mirror` holds for `line`: from one lookup, and checked, so never half of two pushes.
pub fn pair(mirror: &Path, line: &str) -> Result<Holds, Reason> {
    let ids = value(mirror, line)?.into_iter().collect::<Vec<_>>();
    Ok(holds(mirror, &ids)?.pop().unwrap_or(Holds::Nothing))
}

/// What `mirror` holds, by line id. A line it holds nothing for is not in it.
pub fn pairs(mirror: &Path) -> Result<Vec<(String, Holds)>, Reason> {
    let (lines, ids): (Vec<_>, Vec<_>) = refs(mirror, LINES)?.into_iter().unzip();
    Ok(lines.into_iter().zip(holds(mirror, &ids)?).collect())
}

/// The commits at which the history in `mirror` was cut (a shallow clone's push). Git reads such
/// a commit as one with no parent, so its own change cannot be told. No git is run: `id` is of a
/// commit that was read in the mirror before, which is when this can be told of it (a push writes
/// where it is cut before anything reaches its commits).
pub fn cuts(mirror: &Path, id: &str) -> Result<Vec<String>, Reason> {
    let format = if id.len() == 40 { Format::Sha1 } else { Format::Sha256 };
    Ok(cut_at(&mirror.join("shallow"), format)?.unwrap_or_default().lines().map(str::to_string).collect())
}

/// The value of `line`'s ref.
fn value(mirror: &Path, line: &str) -> Result<Option<String>, Reason> {
    named(line)?;
    Ok(refs(mirror, &format!("{LINES}{line}"))?.into_iter().find(|(name, _)| name == line).map(|(_, id)| id))
}

/// The lines' refs under `pattern` and their values; none of the objects is read. **Only of a
/// mirror as it was made**: its settings are checked at each read, beside git's list and not
/// before it, for time; the list starts nothing they could name, and is not looked at till then.
fn refs(mirror: &Path, pattern: &str) -> Result<Vec<(String, String)>, Reason> {
    there(mirror)?;
    let out = std::thread::scope(|s| {
        let made = s.spawn(|| as_made(mirror, MIRROR));
        let out = run(git(mirror, &["for-each-ref", "--format=%(objectname) %(refname)", pattern]), b"", LOOK_LIMIT, &[]);
        made.join().unwrap_or_else(|_| Err(other("the check of the settings failed")))?;
        out
    })?;
    // Git leaves out one it cannot read, with a warning: the line would seem to have none.
    if !out.stderr.is_empty() {
        return Err(Reason::BrokenRef);
    }
    Ok(text(&out.stdout).lines().filter_map(|l| l.split_once(' ')).filter_map(|(id, name)| Some((name.strip_prefix(LINES)?.to_string(), id.to_string()))).collect())
}

/// What each of `ids`, a ref's value, is. **Its kind and size are asked first**, and only a
/// commit of a pair's size is read.
fn holds(mirror: &Path, ids: &[String]) -> Result<Vec<Holds>, Reason> {
    let batch = |how: &str, ids: &[&str]| match ids {
        [] => Ok(vec![]),
        _ => run(git(mirror, &["cat-file", how]), ids.iter().map(|id| format!("{id}\n")).collect::<String>().as_bytes(), LOOK_LIMIT, &[]).map(|out| out.stdout),
    };
    let small = |head: &str| -> Option<usize> {
        let (_, size) = head.split_once(" commit ")?;
        size.parse().ok().filter(|n| *n <= PAIR_MOST)
    };
    let kinds = text(&batch("--batch-check", &ids.iter().map(String::as_str).collect::<Vec<_>>())?);
    let ours: Vec<&str> = ids.iter().zip(kinds.lines()).filter(|(_, kind)| small(kind).is_some()).map(|(id, _)| id.as_str()).collect();
    let bodies = batch("--batch", &ours)?;
    let mut rest = &bodies[..];
    let mut pairs = HashMap::new();
    for id in ours {
        let end = rest.iter().position(|b| *b == b'\n').ok_or_else(|| other("git ended early"))?;
        let size = small(&String::from_utf8_lossy(&rest[..end])).ok_or_else(|| other("git answered for another object"))?;
        let body = rest.get(end + 1..end + 1 + size).ok_or_else(|| other("git ended early"))?;
        rest = rest.get(end + size + 2..).unwrap_or_default();
        if let Some(pair) = read(body, if id.len() == 40 { Format::Sha1 } else { Format::Sha256 }) {
            pairs.insert(id, pair);
        }
    }
    Ok(ids.iter().map(|id| pairs.get(id.as_str()).map_or_else(|| Holds::Unreadable { id: id.clone() }, |pair| Holds::Pair(Held { id: id.clone(), pair: pair.clone() }))).collect())
}

// ---- A pair's commit

/// The commit that says `pair`, byte for byte: the same pair has the same id. Its parents carry
/// both ends' histories into the mirror; its tree is the empty one.
fn written(pair: &Pair, format: Format) -> String {
    let tree = match format {
        Format::Sha1 => "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
        Format::Sha256 => "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321",
    };
    let Pair { head, base, of } = pair;
    let parents: String = [Some(head), base.as_ref().filter(|b| *b != head)].into_iter().flatten().map(|p| format!("parent {p}\n")).collect();
    let who = "workriver <workriver> 0 +0000";
    let (branch, from) = (escaped(&of.branch), escaped(of.base.as_deref().unwrap_or_default()));
    format!("tree {tree}\n{parents}author {who}\ncommitter {who}\n\nhead {head}\nbase {}\nbranch {branch}\nfrom {from}\n", base.as_deref().unwrap_or("none"))
}

/// The pair a commit says, if it is byte for byte what [`written`] makes of it.
fn read(commit: &[u8], format: Format) -> Option<Pair> {
    let commit = std::str::from_utf8(commit).ok()?;
    let mut lines = commit.split_once("\n\n")?.1.lines();
    let mut field = |name: &str| lines.next()?.strip_prefix(name)?.strip_prefix(' ');
    let head = field("head")?.to_string();
    let base = Some(field("base")?.to_string()).filter(|b| b != "none");
    let of = Definition { branch: unescaped(field("branch")?)?, base: Some(unescaped(field("from")?)?).filter(|b| !b.is_empty()) };
    let pair = Pair { head, base, of };
    let whole = is_id(&pair.head, format) && pair.base.as_ref().is_none_or(|b| is_id(b, format));
    (whole && written(&pair, format) == commit).then_some(pair)
}

/// A name with every byte but `A-Z a-z 0-9 . _ / -` as `%` and two hex digits: one spelling for
/// each name, on one line.
fn escaped(name: &str) -> String {
    name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"._/-".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn unescaped(name: &str) -> Option<String> {
    let mut bytes = vec![];
    let mut rest = name.as_bytes();
    while let [b, after @ ..] = rest {
        rest = after;
        bytes.push(if *b == b'%' {
            let hex = std::str::from_utf8(after.get(..2)?).ok()?;
            rest = &after[2..];
            u8::from_str_radix(hex, 16).ok()?
        } else {
            *b
        });
    }
    String::from_utf8(bytes).ok()
}

fn is_id(id: &str, format: Format) -> bool {
    let len = if format == Format::Sha1 { 40 } else { 64 };
    id.len() == len && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// An id that is part of a path or a ref: never more than one name.
fn named(id: &str) -> Result<(), Reason> {
    let one = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    one.then_some(()).ok_or_else(|| other("not an id"))
}

// ---- The directories

/// A repository of ours is a directory of its own, this account's, that git takes for itself and
/// nothing else: given one with another inside, git's receiving side goes to that one.
fn there(dir: &Path) -> Result<(), Reason> {
    use std::os::unix::fs::MetadataExt;
    let kind = |name: &str| std::fs::symlink_metadata(dir.join(name));
    match std::fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(if dir.parent().is_some_and(Path::is_dir) { Reason::NoMirror } else { Reason::NoRoot }),
        Err(e) => return Err(io(e)),
        // SAFETY: geteuid takes nothing and always succeeds.
        Ok(there) if !there.is_dir() || there.uid() != unsafe { libc::geteuid() } => return Err(Reason::NotOurs),
        Ok(_) => {}
    }
    let bare = ["objects", "refs"].iter().all(|name| kind(name).is_ok_and(|k| k.is_dir())) && ["HEAD", "config"].iter().all(|name| kind(name).is_ok_and(|k| k.is_file()));
    let alone = ELSEWHERE.iter().all(|name| kind(name).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound));
    (bare && alone).then_some(()).ok_or(Reason::NotOurs)
}

/// The format of a repository of ours whose settings are `settings` and what `git init` writes,
/// each once and nothing else; `NotOurs` for any other.
fn as_made(dir: &Path, settings: &[(&str, &str, &str)]) -> Result<Format, Reason> {
    // The file itself: from one that contradicts itself git would make out no repository.
    let mut list = git(dir, &["config", "--list", "--null", "--file"]);
    list.arg(dir.join("config"));
    let out = match run(list, b"", LOOK_LIMIT, &[]) {
        Err(Reason::BadConfig) => return Err(Reason::NotOurs),
        out => text(&out?.stdout),
    };
    // Each is `name LF value NUL`; one without a value has no line feed.
    let have: Vec<(&str, &str)> = out.split_terminator('\0').map(|l| l.split_once('\n').unwrap_or((l, ""))).collect();
    let of = |name: &str| have.iter().filter(|(n, _)| *n == name).map(|(_, v)| *v).collect::<Vec<_>>();
    let mut must = vec![("core.bare".to_string(), "true")];
    must.extend(settings.iter().map(|(section, name, value)| (format!("{section}.{}", name.to_lowercase()), *value)));
    let kept = must.iter().all(|(name, value)| of(name) == [*value]);
    let known = have.iter().all(|(n, _)| INIT.contains(n) || must.iter().any(|(name, _)| name == n));
    // Each once: git takes the last of two. An extension counts from version 1 on.
    let once = have.iter().all(|(n, _)| of(n).len() == 1);
    let version = of("core.repositoryformatversion");
    let extended = have.iter().any(|(n, _)| n.starts_with("extensions."));
    let sound = (version == ["1"] || version == ["0"] && !extended) && matches!(of("extensions.refstorage")[..], [] | ["files"]);
    if !(kept && known && once && sound) {
        return Err(Reason::NotOurs);
    }
    of("extensions.objectformat").first().map_or(Ok(Format::Sha1), |name| format_named(name.as_bytes()))
}

/// Whether both are there and are one directory, by whatever path.
pub fn same(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let of = |path| std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()));
    of(a).is_some_and(|a| of(b) == Some(a))
}

/// A new repository of ours at `at`, with `settings` and cut at `cut`, whole once it has that name:
/// it is made beside it under a name nothing has, its settings are read back, and it is renamed.
/// **When that fails, what was made stays**: by then its path can lead to another directory.
fn made(at: &Path, format: Format, settings: &[(&str, &str, &str)], cut: Option<&str>) -> Result<(), Reason> {
    use std::os::unix::fs::DirBuilderExt;
    let name = at.file_name().ok_or_else(|| other("not a directory's name"))?.to_string_lossy();
    let free = (0..UNFINISHED_MOST).map(|n| at.with_file_name(format!("{UNFINISHED}{name}.{n}"))).find_map(|dir| match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
        made => Some(made.map(|()| dir)),
    });
    let Some(dir) = free else {
        // A reason never shows a path; the log does.
        tracing::warn!(place = %at.with_file_name("").display(), "unfinished directories are in the way: remove {UNFINISHED}{name}.*");
        return Err(other(&format!("{UNFINISHED_MOST} unfinished directories are in the way: remove {UNFINISHED}{name}.* (the log says where)")));
    };
    let dir = dir.map_err(io)?;
    init(&dir, format, settings)?;
    if let Some(cut) = cut { std::fs::write(dir.join("shallow"), cut).map_err(io)? }
    std::fs::rename(&dir, at).map_err(io)
}

/// A bare repository in the empty directory `dir`, with `settings` and no template's files.
fn init(dir: &Path, format: Format, settings: &[(&str, &str, &str)]) -> Result<(), Reason> {
    use std::io::Write;
    let of = if format == Format::Sha1 { "--object-format=sha1" } else { "--object-format=sha256" };
    run(git(dir, &["init", "--quiet", "--bare", "--template=", "--initial-branch=main", "--ref-format=files", of]), b"", LOOK_LIMIT, &[])?;
    let lines: String = settings.iter().map(|(section, name, value)| format!("[{section}]\n\t{name} = {value}\n")).collect();
    let mut config = std::fs::OpenOptions::new().append(true).open(dir.join("config")).map_err(io)?;
    config.write_all(lines.as_bytes()).and_then(|()| config.sync_all()).map_err(io)?;
    there(dir)?;
    (as_made(dir, settings)? == format).then_some(()).ok_or(Reason::NotOurs)
}

/// Where the pair `old` is in `own` and its head is not among `objects`: the repository was cloned
/// anew since. Git asks of each push whether it only goes forward, and ends where it cannot read
/// that. **So the pair `new` stands in for `old`**, in `own`, for a git that reads what stands in
/// under the refs this names: `old`'s alone, since of two that stand in for each other git reads
/// neither. What the ref must be is not asked of it, and what is sent is worked out without it.
fn replaced(own: &Path, objects: &Path, old: &str, new: &str) -> Result<Option<String>, Reason> {
    let mut head = git(own, &["cat-file", "-e", &format!("{old}^1")]);
    head.env("GIT_ALTERNATE_OBJECT_DIRECTORIES", quoted(objects));
    // 128: `own` does not have `old` either, and git asks nothing of it then.
    let gone = run(head, b"", LOOK_LIMIT, &[1, 128])?.status.code() == Some(1);
    if !gone { return Ok(None) }
    let refs = format!("refs/workriver-replacements/{old}/");
    let mut put = git(own, &["replace", "--force", old, new]);
    put.env("GIT_REPLACE_REF_BASE", &refs);
    run(put, b"", LOOK_LIMIT, &[])?;
    Ok(Some(refs))
}

/// What a push borrows of the repository at `place`: its format, the directory of its objects,
/// its git directory, and where its history is cut.
fn borrowed(place: &Path) -> Result<(Format, PathBuf, PathBuf, Option<String>), Reason> {
    let args = ["rev-parse", "--path-format=absolute", "--show-object-format", "--git-path", "objects", "--git-common-dir"];
    let out = run(runner::command(place, &args), b"", LOOK_LIMIT, &[])?.stdout;
    let lines: Vec<&[u8]> = out.strip_suffix(b"\n").unwrap_or(&out).split(|b| *b == b'\n').collect();
    let [format, objects, common] = lines[..] else { return Err(other("the repository's path cannot be used")) };
    let path = |bytes: &[u8]| PathBuf::from(OsString::from_vec(bytes.to_vec()));
    let (format, common) = (format_named(format)?, path(common));
    let cut = cut_at(&common.join("shallow"), format)?;
    Ok((format, path(objects), common, cut))
}

/// The directory a machine pushes from: the first of `own`, `own.1`, `own.2` … that is as we make
/// it, of the place's format and cut where the place is (a push from a cut that moved fails
/// without that); made under the first name that nothing has. **What is not so is left as it is**,
/// and so is the repository that is copied, whose git directory is `common`.
fn kept(own: &Path, common: &Path, format: Format, cut: Option<&str>) -> Result<PathBuf, Reason> {
    let mut at = own.to_path_buf();
    for n in 1.. {
        match there(&at).and_then(|()| as_made(&at, OWN)) {
            Ok(of) if of == format && !same(&at, common) && cut_at(&at.join("shallow"), format).is_ok_and(|have| have.as_deref() == cut) => break,
            Err(Reason::NoMirror) => {
                made(&at, format, OWN, cut)?;
                break;
            }
            Ok(_) | Err(Reason::NotOurs) => {}
            Err(why) => return Err(why),
        }
        let mut next = own.as_os_str().to_owned();
        next.push(format!(".{n}"));
        at = next.into();
    }
    Ok(at)
}

/// The commits at which a history is cut, as the file `path` says them, one full id a line; None
/// without that file. **The file may be anything an agent put there**: it is opened without
/// following a link or waiting for a writer, looked at as what was opened, and read to a limit.
fn cut_at(path: &Path, format: Format) -> Result<Option<String>, Reason> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        file => file.map_err(|_| Reason::BadCut)?,
    };
    let mut said = String::new();
    let regular = file.metadata().is_ok_and(|m| m.is_file());
    let whole = regular && file.take(CUT_MOST + 1).read_to_string(&mut said).is_ok_and(|n| n as u64 <= CUT_MOST);
    (whole && said.split_terminator('\n').all(|id| is_id(id, format))).then_some(Some(said)).ok_or(Reason::BadCut)
}

/// Whether the repository of `objects` is a partial clone: git marks each pack it fetched so.
fn is_partial(objects: &Path) -> bool {
    std::fs::read_dir(objects.join("pack")).is_ok_and(|mut files| files.any(|f| f.is_ok_and(|f| f.path().extension().is_some_and(|e| e == "promisor"))))
}

/// A path as git's list of object directories takes it, whatever is in it.
fn quoted(path: &Path) -> OsString {
    let mut out = vec![b'"'];
    for b in path.as_os_str().as_bytes() {
        if matches!(b, b'"' | b'\\') {
            out.push(b'\\');
        }
        out.push(*b);
    }
    out.push(b'"');
    OsString::from_vec(out)
}

// ---- Git

/// Git on a repository of ours at `dir`, with the fixed words of every read.
fn git(dir: &Path, args: &[&str]) -> Command {
    git_by(runner::GIT, dir, args)
}

fn git_by(words: &str, dir: &Path, args: &[&str]) -> Command {
    let mut words = words.split(' ');
    let mut c = Command::new(words.next().unwrap_or("git"));
    let mut at = OsString::from("--git-dir=");
    at.push(dir);
    c.args(words).arg(at).args(args);
    c
}

/// Runs git, for `limit` at most; exit codes in `ok` besides 0 count as success. **No setting but
/// the repository's own is read, on either side of a push** ([`runner::isolate`]).
fn run(mut cmd: Command, input: &[u8], limit: Duration, ok: &[i32]) -> Result<Output, Reason> {
    runner::isolate(&mut cmd);
    ended(runner::run_within(cmd, input, limit), ok)
}

fn ended(run: std::io::Result<Option<Output>>, ok: &[i32]) -> Result<Output, Reason> {
    let out = match run {
        Ok(Some(out)) => out,
        Ok(None) => return Err(Reason::TimedOut),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Reason::NoGit),
        Err(e) => return Err(io(e)),
    };
    match out.status.code() {
        Some(0) => Ok(out),
        // The shell's word for a program that is not there.
        Some(127) => Err(Reason::NoGit),
        Some(code) if ok.contains(&code) => Ok(out),
        _ => {
            let said = first_words(&out.stderr);
            Err(match runner::too_old(&said) {
                Some(found) => Reason::GitTooOld { found, required: runner::REQUIRED.into() },
                // `bad config line 1 in file …`, `bad boolean config value …` and their like.
                None if said.starts_with("fatal: bad ") && said.contains(" config ") => Reason::BadConfig,
                None => other(&said),
            })
        }
    }
}

fn format_named(name: &[u8]) -> Result<Format, Reason> {
    match text(name).as_str() {
        "sha1" => Ok(Format::Sha1),
        "sha256" => Ok(Format::Sha256),
        _ => Err(other("an object format that is not known")),
    }
}

fn text(out: &[u8]) -> String {
    String::from_utf8_lossy(out).trim().to_string()
}

/// Why a push over ssh ended: the line before git's own last words, which say only that the other
/// side went, is ssh's or the other side's. Else as [`first_words`].
fn why_it_went(err: &[u8]) -> String {
    let said = text(err);
    let lines: Vec<_> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    let went = lines.iter().position(|l| ["fatal: Could not read from remote repository.", "fatal: the remote end hung up unexpectedly"].contains(l));
    went.and_then(|at| lines.get(at.checked_sub(1)?)).map_or_else(|| first_words(err), |l| l.to_string())
}

/// The line that says what went wrong: git's first `fatal:` or `error:`, or its first.
fn first_words(err: &[u8]) -> String {
    let err = text(err);
    err.lines().find(|l| l.starts_with("fatal:") || l.starts_with("error:")).or(err.lines().next()).unwrap_or("git ended without a word").to_string()
}

fn other(detail: &str) -> Reason {
    Reason::Other { detail: clean(detail) }
}

fn io(e: std::io::Error) -> Reason {
    other(&e.to_string())
}

/// Git's words as they may be shown: one line, no path, nothing that moves or turns the text,
/// not too long. **Where a path ends cannot be told** (a name has spaces and quotes of its own),
/// so nothing after its start is kept; and where its start cannot be told either, nothing is.
fn clean(said: &str) -> String {
    let hidden = |c: &char| (c.is_control() && !c.is_whitespace())
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}');
    let said: String = said.chars().filter(|c| !hidden(c)).collect();
    let words: Vec<&str> = said.split_whitespace().collect();
    let first = words.iter().position(|word| word.contains('/'));
    let words = match first {
        None => words,
        Some(k) if words[k].trim_start_matches(['\'', '"']).starts_with('/') => [&words[..k], &["…"]].concat(),
        Some(_) => vec!["…"],
    };
    words.join(" ").chars().take(DETAIL_MOST).collect()
}

impl Reason {
    /// This reason as another machine said it: its text is cleaned again here, whatever that
    /// machine did with it, and what this side knows itself is not taken from there.
    pub fn received(self) -> Reason {
        // Digits and dots, and few.
        let version = |v: &str| v.len() <= 20 && v.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        match self {
            Reason::Refused { detail } => Reason::Refused { detail: clean(&detail) },
            Reason::Other { detail } => other(&detail),
            Reason::GitTooOld { found, .. } if version(&found) => Reason::GitTooOld { found, required: runner::REQUIRED.into() },
            Reason::GitTooOld { .. } => other("its git is too old"),
            reason => reason,
        }
    }
}

impl Pair {
    /// Whether this pair shows nothing where `held`, of the same definition, has a change to
    /// show: the branch has met its base at its own head since. Two histories that never met had
    /// none to show.
    pub fn empties(&self, held: &Pair) -> bool {
        let empty = |p: &Pair| p.base.as_ref() == Some(&p.head);
        empty(self) && held.base.is_some() && !empty(held) && held.of == self.of
    }

    /// Whether this pair, just seen, is to be pushed over `held`. Not when it is the same. Nor
    /// when it empties it with held's head in its own history (`past`, by [`within`], or its very
    /// head): merged, and the last change seen stays. A branch moved back to its base is not that.
    pub fn replaces(&self, held: Option<&Pair>, past: Option<&str>) -> bool {
        held.is_none_or(|h| h != self && !(self.empties(h) && (h.head == self.head || past == Some(&h.head))))
    }
}

#[cfg(test)]
mod tests;
