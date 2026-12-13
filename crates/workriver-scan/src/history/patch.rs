// git's own patch of a part of a change (the page's code view: a line's diff, page.md 14.1):
// the files of a window, each with its patch as git writes it, read in one git call.
//
// File names are text another wrote: git is given them as literal pathspecs after `--`, and
// the revisions as full ids after `--end-of-options`; nothing of a name is read back out of
// the patch (a file's patch is found by its place in git's order, which is the entries').
// A pathspec names a folder's files too, so every other entry under an asked path is excluded
// by name: git writes the files asked and nothing more (a file deleted and a folder of its
// name added is an ordinary change).
use std::path::Path;

use serde::Serialize;

use crate::*;

/// ponytail: a text file version larger than this is left out of the diff; stream or page when needed.
pub(crate) const MAX_TEXT: usize = 512 * 1024;

/// A changed file with git's patch of it.
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct FilePatch {
    pub path: String,
    /// git's state of the change ("A", "M", "D", "T"), as the entries name it.
    pub status: String,
    /// Lines added and removed, counted in the patch's hunks: what is shown is what is counted.
    pub add: u32,
    pub del: u32,
    /// git's patch of the file: its `diff --git` head, its extended heads (modes, index,
    /// `Binary files … differ`), then its hunks. None when `omitted`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    /// Not read: a side is over the size limit of a text, or its patch is not UTF-8 (a patch
    /// is shown as it is or not at all).
    pub omitted: bool,
}

/// What a window's patch is of: the change between two commits, or one commit's own.
#[derive(Clone, Copy, Debug)]
pub enum Diffed<'a> {
    /// From one commit id to another, as [`changed`] lists it.
    Range { from: &'a str, to: &'a str },
    /// One commit id's own change, as [`changed_in`] lists it.
    Commit(&'a str),
}

/// The entries of `listed` (by [`changed`] or [`changed_in`] for `of`) from place `from`, up to
/// `most_files` of them and as many as their texts fit in `most_bytes` (at least one), each
/// with git's patch. **What git reads is bounded before it runs**: each blob's size is asked
/// first, a file with a side over the size limit of a text, or whose path, or an entry's under
/// it, is not git's bytes as they are (not UTF-8: git cannot be asked by it, nor told to leave
/// it out), is listed without a patch (`omitted`) and costs nothing, and the others' sides
/// count against `most_bytes`; git is asked for exactly those files; a page's
/// patch is then at most about its texts' bytes and a byte a line. Two git calls: the sizes,
/// then one patch of the window's files (a second when the window holds a file and files under
/// its name: [`patch_of`]).
pub fn patches(repo: &Path, of: Diffed<'_>, listed: &[Raw], from: usize, most_files: usize, most_bytes: u64) -> Result<Vec<FilePatch>> {
    let entries = &listed[from..listed.len().min(from + most_files)];
    let specs: Vec<String> = entries.iter().flat_map(texted_ids).collect();
    let sizes: std::collections::HashMap<String, Option<u64>> = specs.iter().cloned().zip(blob_sizes(repo, &specs)?).collect();
    let mut taken = Vec::new();
    let mut bytes = 0u64;
    for f in entries {
        let sides = texted_ids(f).iter().map(|id| sizes.get(id).copied().flatten().ok_or_else(|| Error::Git(format!("object {id} is not in the repository")))).collect::<Result<Vec<u64>>>()?;
        // Not read: a side over the size limit of a text, or a path git cannot be asked by alone.
        let unread = !askable(listed, f) || sides.iter().any(|n| *n > MAX_TEXT as u64);
        let cost = if unread { 0 } else { sides.iter().sum() };
        if !taken.is_empty() && bytes + cost > most_bytes {
            break;
        }
        bytes += cost;
        taken.push((f, unread));
    }
    let asked: Vec<&Raw> = taken.iter().filter(|(_, unread)| !unread).map(|(f, _)| *f).collect();
    let mut read = patch_of(repo, of, &asked, listed, None)?.into_iter();
    Ok(taken.into_iter().map(|(f, unread)| with_patch(f, (!unread).then(|| read.next().expect("one patch for each file asked")))).collect())
}

/// Entry `k` of `listed` (by [`changed`] or [`changed_in`] for `of`) with git's patch of it in which every
/// line of the file is context: one hunk of the whole file, its changes marked as in its patch
/// (the code view's expanded context and whole file). **Bounded as a page's file is**: its
/// sides' sizes are asked first, a side over the size limit of a text, or a path git cannot be
/// asked by alone, makes it `omitted` and costs nothing more; the context asked is the larger side's size in bytes and one, never
/// fewer than its lines. Two git calls.
pub fn whole(repo: &Path, of: Diffed<'_>, listed: &[Raw], k: usize) -> Result<FilePatch> {
    let f = &listed[k];
    if !askable(listed, f) {
        return Ok(with_patch(f, None));
    }
    let specs = texted_ids(f);
    let sides = blob_sizes(repo, &specs)?.into_iter().zip(&specs).map(|(n, id)| n.ok_or_else(|| Error::Git(format!("object {id} is not in the repository")))).collect::<Result<Vec<u64>>>()?;
    if sides.iter().any(|n| *n > MAX_TEXT as u64) {
        return Ok(with_patch(f, None));
    }
    let context = sides.iter().max().copied().unwrap_or(0) + 1;
    let read = patch_of(repo, of, &[f], listed, Some(context))?;
    Ok(with_patch(f, read.into_iter().next()))
}

/// `f` with its patch as git wrote it, counted; none, or one not UTF-8, makes it `omitted`.
fn with_patch(f: &Raw, patch: Option<Vec<u8>>) -> FilePatch {
    let text = patch.and_then(|p| String::from_utf8(p).ok());
    let (add, del) = text.as_deref().map_or((0, 0), counted);
    FilePatch { path: f.path.clone(), status: f.status.clone(), add, del, omitted: text.is_none(), patch: text }
}

/// How many of git's `diff --git` sections `f` has, known from its modes before git runs: two
/// when both sides exist and are of different kinds (a type change: a delete of the one, an add
/// of the other), one otherwise.
fn sections(f: &Raw) -> usize {
    let kind = |m: &str| u32::from_str_radix(m, 8).map(|m| m & 0o170000);
    if f.modes[0] != GONE && f.modes[1] != GONE && kind(&f.modes[0]) != kind(&f.modes[1]) { 2 } else { 1 }
}

/// The ids of `f`'s sides that have a text (it exists and is no submodule's pointer).
fn texted_ids(f: &Raw) -> Vec<String> {
    (0..2).filter(|&k| f.texted(k)).map(|k| f.ids[k].clone()).collect()
}

/// Whether `p` is under `folder` (a path below a folder of that name).
fn inside(p: &str, folder: &str) -> bool {
    p.len() > folder.len() && p.starts_with(folder) && p.as_bytes()[folder.len()] == b'/'
}

/// The entries of `listed` under `f`'s path, as a folder of that name.
fn under<'a>(listed: &'a [Raw], f: &'a Raw) -> impl Iterator<Item = &'a Raw> {
    listed.iter().filter(|e| inside(&e.path, &f.path))
}

/// Whether git can be asked for `f` alone: its path is git's bytes, and so is every entry's
/// under it (a folder of its name is excluded by the names of its folders and files).
fn askable(listed: &[Raw], f: &Raw) -> bool {
    f.exact && under(listed, f).all(|e| e.exact)
}

/// git's patch of each of `asked` (entries of `listed`, in git's order), its sections joined, in
/// that order: no renames, no external diff or text conversion, no colour, names as they are
/// (`core.quotePath` off: git still quotes a name it cannot write plainly, which is never read
/// back), a blank context line with its mark whatever git is set to (`diff.suppressBlankEmpty`
/// off); with `context` lines of context around each change (git's three otherwise).
///
/// A pathspec names a folder's files too (a file deleted and a folder of its name added), and
/// git's exclusion wins over a name asked. So each path is a literal pathspec, and what
/// `listed` holds under it is excluded by the folders and files right under it (`f/c`: one
/// argument for a folder of any size; never `f/`, which also names a submodule `f`). A path
/// under another asked one is asked in a later call, so nothing under an asked path is asked
/// in its call: one git call, two when a page holds a file and files under its name (no path is
/// a file on both sides with files under it, so never more). Each call gives exactly the
/// sections its files have, or the read fails.
fn patch_of(repo: &Path, of: Diffed<'_>, asked: &[&Raw], listed: &[Raw], context: Option<u64>) -> Result<Vec<Vec<u8>>> {
    let mut got: std::collections::HashMap<&str, Vec<u8>> = std::collections::HashMap::new();
    let mut left: Vec<&Raw> = asked.to_vec();
    while !left.is_empty() {
        let (now, later): (Vec<&Raw>, Vec<&Raw>) = left.iter().partition(|f| !left.iter().any(|a| inside(&f.path, &a.path)));
        let read = split(&git_patch(repo, of, &now, listed, context)?);
        let wanted: usize = now.iter().map(|f| sections(f)).sum();
        if read.len() != wanted {
            return Err(Error::Git(format!("git's patch has {} sections where {wanted} were asked", read.len())));
        }
        let mut read = read.into_iter();
        for f in &now {
            got.insert(f.path.as_str(), read.by_ref().take(sections(f)).flatten().collect());
        }
        left = later;
    }
    Ok(asked.iter().map(|f| got.remove(f.path.as_str()).expect("each asked path is read in one call")).collect())
}

/// The most bytes of paths one git call of [`git_patch`] is given: workriver's own bound, under
/// every system's bound for a process's arguments (macOS's 1 MiB in all, Linux's 128 KiB for one
/// argument), so a read too wide for it fails the same everywhere.
const MAX_SPEC_BYTES: usize = 64 << 10;

/// One git call of [`patch_of`]: `files`, none under another. Its paths over
/// [`MAX_SPEC_BYTES`] fail the read before git runs.
///
/// **A file's attributes are its commit's** (`--attr-source=<to>`, the commit itself for one
/// commit's own change): a `.gitattributes` in the work tree or the index, which no commit
/// holds, changes nothing of the patch. `--attr-source` is git 2.41's (the fixed words already
/// ask 2.45's `--no-lazy-fetch`); an older git refuses the option and the read fails. Not
/// covered by it (gitattributes(5) of git 2.49, and run): the repository's own
/// `info/attributes` and the attributes files of the config (`core.attributesFile`, the
/// system's), which git reads whatever the source. They can turn a text's patch into
/// `Binary files … differ` or change its hunks' headers; they start no program here (no
/// external diff, no textconv).
fn git_patch(repo: &Path, of: Diffed<'_>, files: &[&Raw], listed: &[Raw], context: Option<u64>) -> Result<Vec<u8>> {
    let mut specs: Vec<String> = files.iter().map(|f| format!(":(literal){}", f.path)).collect();
    let mut out = std::collections::BTreeSet::new();
    for f in files {
        out.extend(under(listed, f).map(|e| {
            let rest = &e.path[f.path.len() + 1..];
            &e.path[..f.path.len() + 1 + rest.find('/').unwrap_or(rest.len())]
        }));
    }
    specs.extend(out.iter().map(|p| format!(":(exclude,literal){p}")));
    let bytes: usize = specs.iter().map(String::len).sum();
    if bytes > MAX_SPEC_BYTES {
        return Err(Error::Git(format!("git would be given {bytes} bytes of paths, over {MAX_SPEC_BYTES}")));
    }
    let unified = context.map(|n| format!("-U{n}"));
    let attributes = format!("--attr-source={}", match of {
        Diffed::Range { to, .. } => to,
        Diffed::Commit(hash) => hash,
    });
    let mut args = vec![attributes.as_str(), "-c", "core.quotePath=false", "-c", "diff.suppressBlankEmpty=false", "diff-tree", "-r", "-p", "--no-renames", "--no-ext-diff", "--no-textconv", "--no-color", "--src-prefix=a/", "--dst-prefix=b/"];
    args.extend(unified.as_deref());
    match of {
        Diffed::Range { from, to } => args.extend(["--end-of-options", from, to]),
        Diffed::Commit(hash) => args.extend(["--root", "--no-commit-id", "--diff-merges=first-parent", "--end-of-options", hash]),
    }
    args.push("--");
    args.extend(specs.iter().map(String::as_str));
    run(repo, &args, &[])
}

/// A patch of several files cut into each file's: each begins with a line `diff --git `. No
/// line of a hunk can begin so (each starts with a space, `+`, `-`, `\` or `@`).
fn split(out: &[u8]) -> Vec<Vec<u8>> {
    const HEAD: &[u8] = b"diff --git ";
    let mut files: Vec<Vec<u8>> = Vec::new();
    for line in out.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(HEAD) || files.is_empty() {
            files.push(Vec::new());
        }
        files.last_mut().expect("pushed").extend_from_slice(line);
    }
    files
}

/// Lines added and removed in a file's patch: those of its hunks, after a section's first `@@`
/// (the `---` and `+++` heads before it are names, not lines).
fn counted(patch: &str) -> (u32, u32) {
    let mut in_hunks = false;
    let (mut add, mut del) = (0, 0);
    for l in patch.lines() {
        match l.as_bytes().first() {
            Some(b'd') if l.starts_with("diff --git ") => in_hunks = false,
            Some(b'@') if l.starts_with("@@") => in_hunks = true,
            Some(b'+') if in_hunks => add += 1,
            Some(b'-') if in_hunks => del += 1,
            _ => {}
        }
    }
    (add, del)
}
