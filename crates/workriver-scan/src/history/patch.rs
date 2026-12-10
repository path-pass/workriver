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
/// then one patch of the window's files.
pub fn patches(at: &Runner, repo: &Path, of: Diffed<'_>, listed: &[Raw], from: usize, most_files: usize, most_bytes: u64) -> Result<Vec<FilePatch>> {
    let entries = &listed[from..listed.len().min(from + most_files)];
    let specs: Vec<String> = entries.iter().flat_map(texted_ids).collect();
    let sizes: std::collections::HashMap<String, Option<u64>> = specs.iter().cloned().zip(blob_sizes(at, repo, &specs)?).collect();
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
    let asked: Vec<&str> = taken.iter().filter(|(_, unread)| !unread).map(|(f, _)| f.path.as_str()).collect();
    let read = split(&patch_of(at, repo, of, &asked, listed, None)?);
    let wanted: usize = taken.iter().filter(|(_, unread)| !unread).map(|(f, _)| sections(f)).sum();
    if read.len() != wanted {
        return Err(Error::Git(format!("git's patch has {} sections where {wanted} were asked", read.len())));
    }
    let mut read = read.into_iter();
    Ok(taken.into_iter().map(|(f, unread)| with_patch(f, (!unread).then(|| read.by_ref().take(sections(f)).flatten().collect()))).collect())
}

/// Entry `k` of `listed` (by [`changed`] or [`changed_in`] for `of`) with git's patch of it in which every
/// line of the file is context: one hunk of the whole file, its changes marked as in its patch
/// (the code view's expanded context and whole file). **Bounded as a page's file is**: its
/// sides' sizes are asked first, a side over the size limit of a text, or a path git cannot be
/// asked by alone, makes it `omitted` and costs nothing more; the context asked is the larger side's size in bytes and one, never
/// fewer than its lines. Two git calls.
pub fn whole(at: &Runner, repo: &Path, of: Diffed<'_>, listed: &[Raw], k: usize) -> Result<FilePatch> {
    let f = &listed[k];
    if !askable(listed, f) {
        return Ok(with_patch(f, None));
    }
    let specs = texted_ids(f);
    let sides = blob_sizes(at, repo, &specs)?.into_iter().zip(&specs).map(|(n, id)| n.ok_or_else(|| Error::Git(format!("object {id} is not in the repository")))).collect::<Result<Vec<u64>>>()?;
    if sides.iter().any(|n| *n > MAX_TEXT as u64) {
        return Ok(with_patch(f, None));
    }
    let context = sides.iter().max().copied().unwrap_or(0) + 1;
    let read = split(&patch_of(at, repo, of, &[f.path.as_str()], listed, Some(context))?);
    if read.len() != sections(f) {
        return Err(Error::Git(format!("git's patch has {} sections where {} were asked", read.len(), sections(f))));
    }
    Ok(with_patch(f, Some(read.concat())))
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

/// The entries of `listed` under `f`'s path, as a folder of that name.
fn under<'a>(listed: &'a [Raw], f: &'a Raw) -> impl Iterator<Item = &'a Raw> {
    listed.iter().filter(|e| e.path.len() > f.path.len() && e.path.starts_with(f.path.as_str()) && e.path.as_bytes()[f.path.len()] == b'/')
}

/// Whether git can be asked for `f` alone: its path is git's bytes, and so is every entry's
/// under it (each is excluded by name).
fn askable(listed: &[Raw], f: &Raw) -> bool {
    f.exact && under(listed, f).all(|e| e.exact)
}

/// git's patch of `paths` (in git's order; entries of `listed`) for `of`: no renames, no
/// external diff or text conversion, no colour, names as they are (`core.quotePath` off: git
/// still quotes a name it cannot write plainly, which is never read back), a blank context line
/// with its mark whatever git is set to (`diff.suppressBlankEmpty` off), each path a literal
/// pathspec and every other entry of `listed` under one of them excluded; with `context` lines
/// of context around each change (git's three otherwise).
fn patch_of(at: &Runner, repo: &Path, of: Diffed<'_>, paths: &[&str], listed: &[Raw], context: Option<u64>) -> Result<Vec<u8>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let asked: std::collections::HashSet<&str> = paths.iter().copied().collect();
    let mut specs: Vec<String> = paths.iter().map(|p| format!(":(literal){p}")).collect();
    for f in listed.iter().filter(|f| asked.contains(f.path.as_str())) {
        specs.extend(under(listed, f).filter(|e| !asked.contains(e.path.as_str())).map(|e| format!(":(exclude,literal){}", e.path)));
    }
    let unified = context.map(|n| format!("-U{n}"));
    let mut args = vec!["-c", "core.quotePath=false", "-c", "diff.suppressBlankEmpty=false", "diff-tree", "-r", "-p", "--no-renames", "--no-ext-diff", "--no-textconv", "--no-color", "--src-prefix=a/", "--dst-prefix=b/"];
    args.extend(unified.as_deref());
    match of {
        Diffed::Range { from, to } => args.extend(["--end-of-options", from, to]),
        Diffed::Commit(hash) => args.extend(["--root", "--no-commit-id", "--diff-merges=first-parent", "--end-of-options", hash]),
    }
    args.push("--");
    args.extend(specs.iter().map(String::as_str));
    run(at, repo, &args, &[])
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
