// A unit's code from git: its commits and files, read in full or lightly, and what is
// read again only when a branch moved.
use super::*;

/// The texts of unit `id` as `state` lets its reader see them (none of a blind view's),
/// but for the commits in `have` (short hashes), which the reader has.
pub(super) fn code(state: &core::State, cache: &mut Cache, live: Option<&[RuntimeAgent]>, id: &str, have: &[&str]) -> Option<Code> {
    let u = state.units.iter().find(|u| u.id == id && u.has_code())?;
    cache.refs.clear();
    cache.worktrees.clear();
    cache.read_live.clear();
    (cache.recomputed, cache.reused) = (0, 0);
    cache.take_marks();
    let mut shown = unit(state, live.unwrap_or_default(), u, cache, &Names(HashMap::new()), None);
    if state.reduced {
        hide_unit(&mut shown);
    }
    let commits = shown.commits.into_iter().filter(|c| c.live || !have.contains(&c.id.as_str())).map(|c| CommitCode { id: c.id, files: c.files }).collect();
    Some(Code { code: shown.code, commits, net: shown.net })
}

/// A unit's commits now (oldest first), by the rules of `scan::branch`, and whether git
/// shows it merged. What the branch held is kept, for when it is merged or gone, and where
/// it met its base (`Seen::base_at`): while it is not merged, where they meet now; merged,
/// where they met while it was not, else as the base stood before the merge that took it.
pub(in crate::server) fn unit_commits(at: &scan::Runner, u: &core::Unit, cache: &mut Cache) -> scan::Result<(Vec<scan::Named>, bool)> {
    let place = format!("{}|{}|{}", u.repo, u.branch, u.base);
    let seen = cache.stored.lock().unwrap().seen.get(&u.id).filter(|s| s.place == place).cloned();
    let fork = seen.as_ref().and_then(|s| s.fork.clone());
    let ours = |c: &scan::Named| c.task.as_deref().and_then(parse_task_ref).is_some_and(|(x, _)| x == u.id) || u.links.iter().any(|l| l.hash == c.hash);
    let (commits, fork, merged) = match scan::branch(at, Path::new(&u.repo), &u.base, &u.branch, fork.as_deref(), &ours)? {
        scan::Found::Ahead { commits, fork } => (commits, Some(fork), false),
        scan::Found::Merged(commits) => (commits, fork, true),
        scan::Found::Fresh => (vec![], fork, false),
        scan::Found::Gone => return Ok((seen.map(|s| s.commits).unwrap_or_default(), false)),
    };
    let repo = Path::new(&u.repo);
    let base_at = match commits.last() {
        Some(tip) if !merged => scan::merge_base(at, repo, &u.base, &tip.hash)?,
        // Merged: as the base stood before the merge that took it, from the history; only
        // when that cannot tell (a fast-forward), as last seen at this same tip.
        Some(tip) => match scan::base_before(at, repo, &u.base, &tip.hash)? {
            Some(b) => Some(b),
            None => seen.as_ref().and_then(|s| recorded_at(s, &tip.hash)),
        },
        None => seen.as_ref().and_then(|s| s.base_at.clone()),
    };
    let now = Seen { place, fork, commits: commits.clone(), base_at };
    if seen.as_ref() != Some(&now) {
        let mut stored = cache.stored.lock().unwrap();
        stored.seen.insert(u.id.clone(), now);
        stored.dirty = true;
    }
    Ok((commits, merged))
}

/// Which commits are the unit's, whether git shows it merged, and where it meets its base:
/// as worked out last time while its branch, its base and what is recorded about it stay as
/// they were (one `git for-each-ref` per repository tells); else worked out again
/// (`unit_commits`). A repository whose refs cannot be read is asked nothing more.
fn unit_hashes(at: &scan::Runner, u: &core::Unit, cache: &mut Cache) -> scan::Result<(Vec<String>, bool, Option<String>)> {
    if u.merged.is_some() && !u.merged_commits.is_empty() {
        return Ok((u.merged_commits.clone(), false, met_before(at, u, cache)));
    }
    // Its repository cannot be read: as when git cannot find its branch.
    let Some(refs) = cache.refs(at, u) else { return Ok(last_seen(u, cache)) };
    // A base no ref names: a commit's hash never moves; a branch or tag name is gone, and git's
    // answer known: what was seen last without its branch, else that the base is not there; a
    // symbolic rev (HEAD, main~2) follows what it names, which moves with no ref: worked out
    // again every time.
    let base = scan::tip(&refs, &u.base).map(str::to_string).or_else(|| hash_like(&u.base).then(|| u.base.clone()));
    if base.is_none() && !symbolic(&u.base) {
        return match scan::tip(&refs, &u.branch) {
            None => Ok(last_seen(u, cache)),
            Some(_) => Err(scan::Error::Git(format!("base {} is not in {}", u.base, u.repo))),
        };
    }
    let fork = cache.stored.lock().unwrap().seen.get(&u.id).and_then(|s| s.fork.clone()).unwrap_or_default();
    let key = (|| {
        let base = base?;
        let tip = scan::tip(&refs, &u.branch).unwrap_or("-").to_string();
        // The base's remote copies too: a fetch can merge the branch upstream (`scan::since`).
        let mut up: Vec<&str> = refs.iter().filter(|(r, _)| r.strip_prefix("refs/remotes/").and_then(|r| r.split_once('/')).is_some_and(|(_, b)| b == u.base)).map(|(_, h)| h.as_str()).collect();
        // And the upstream the base has now, whatever its name, and where it points: unset or
        // set to another, what the branch is measured against changes, no hash moved.
        let tracked = scan::upstream(&refs, &u.base).map(|r| format!("{r}={}", refs.get(r).map_or("-", String::as_str)));
        up.extend(tracked.as_deref());
        up.sort();
        Some(format!("{}|{}={tip}|{}={base}|{fork}|{}|{}|{}|{}", u.repo, u.branch, u.base, u.earlier.len(), u.links.len(), u.merged_commits.len(), up.join(",")))
    })();
    let memo = cache.stored.lock().unwrap().memo.get(&u.id).filter(|m| m.based && key.as_ref() == Some(&m.key)).cloned();
    if let Some(m) = memo {
        cache.reused += 1;
        return Ok((m.hashes.clone(), m.merged, m.base_at.clone()));
    }
    cache.recomputed += 1;
    let (list, merged) = unit_commits(at, u, cache)?;
    // Under the fork as now known: what the next read finds unchanged.
    let mut stored = cache.stored.lock().unwrap();
    let fork = stored.seen.get(&u.id).and_then(|s| s.fork.clone()).unwrap_or_default();
    let key = key.map(|k| {
        let mut parts: Vec<&str> = k.split('|').collect();
        parts[3] = &fork;
        parts.join("|")
    });
    let hashes: Vec<String> = list.iter().map(|c| c.hash.clone()).collect();
    for c in list {
        stored.meta.insert(c.hash.clone(), c);
    }
    let base_at = stored.seen.get(&u.id).and_then(|s| s.base_at.clone());
    if let Some(key) = key {
        stored.memo.insert(u.id.clone(), Memo { key, hashes: hashes.clone(), merged, base_at: base_at.clone(), based: true });
    }
    stored.dirty = true;
    Ok((hashes, merged, base_at))
}

/// What a unit's branch held when it was last seen, as `unit_commits` answers when git cannot
/// find the branch: its commits, not merged, and where it met its base then.
fn last_seen(u: &core::Unit, cache: &mut Cache) -> (Vec<String>, bool, Option<String>) {
    let place = format!("{}|{}|{}", u.repo, u.branch, u.base);
    let mut stored = cache.stored.lock().unwrap();
    let list = stored.seen.get(&u.id).filter(|s| s.place == place).map(|s| s.commits.clone()).unwrap_or_default();
    let hashes = list.iter().map(|c| c.hash.clone()).collect();
    for c in list {
        stored.dirty |= stored.meta.insert(c.hash.clone(), c).is_none();
    }
    (hashes, false, stored.seen.get(&u.id).and_then(|s| s.base_at.clone()))
}

/// Whether `rev` may be a commit's hash, whole or abbreviated.
fn hash_like(rev: &str) -> bool {
    (4..=40).contains(&rev.len()) && rev.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `rev` names a commit by something other than a ref: rev syntax (`main~2`,
/// `@{upstream}`, `:/text`) or one of git's own names (`HEAD`, `FETCH_HEAD`).
fn symbolic(rev: &str) -> bool {
    rev.contains(['~', '^', '@', '{', '}', ':']) || (rev.ends_with("HEAD") && rev.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
}

/// Where a unit recorded merged met its base before it merged: as the base (or its upstream)
/// stood before the merge that took its last commit, from the history (worked out once per
/// run); only when that cannot tell (a fast-forward), as last seen at that same tip. None
/// when neither tells.
fn met_before(at: &scan::Runner, u: &core::Unit, cache: &mut Cache) -> Option<String> {
    let tip = u.merged_commits.last()?.clone();
    // First the refs: if they moved, what was not known for want of the tip is asked again.
    let readable = cache.readable(at, u);
    if let Some((_, b)) = cache.before.get(&u.id).filter(|(t, _)| *t == tip) {
        return b.clone();
    }
    // Not in the repository (yet): git cannot tell.
    if cache.is_gone(u, &tip) {
        cache.before.insert(u.id.clone(), (tip, None));
        return None;
    }
    if !readable {
        return None;
    }
    let found = match scan::base_before(at, Path::new(&u.repo), &u.base, &tip) {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!("unit {}: {e}", u.id);
            return None;
        }
    };
    let b = found.or_else(|| cache.stored.lock().unwrap().seen.get(&u.id).and_then(|s| recorded_at(s, &tip)));
    cache.before.insert(u.id.clone(), (tip, b.clone()));
    b
}

/// Where the branch met its base as last seen, if it was seen at `tip`: a record of an
/// earlier tip misses what came after (a last sync of the base, say).
fn recorded_at(seen: &Seen, tip: &str) -> Option<String> {
    seen.commits.last().filter(|c| c.hash == tip).and(seen.base_at.clone())
}

/// A unit's net change against its base, as `git diff from..tip` names it: from where it
/// meets its base (`base_at`), else from where its commits start; its texts read once per
/// pair (`Cache::nets`), none in a bare build. None without commits, or when git cannot
/// tell (the page then counts its commits together).
fn net(at: &scan::Runner, u: &core::Unit, cache: &mut Cache, hashes: &[String], base_at: Option<&str>) -> Option<NetRead> {
    let tip = hashes.last()?;
    let from = base_at.map(str::to_string).unwrap_or_else(|| format!("{}^", hashes[0]));
    let id = format!("{from}..{tip}");
    if !cache.nets.contains_key(&id) {
        if !cache.readable(at, u) || cache.is_gone(u, tip) {
            return None;
        }
        match scan::diff(at, Path::new(&u.repo), &from, tip) {
            Ok(files) => {
                cache.nets.insert(id.clone(), files);
            }
            Err(e) => {
                tracing::warn!("unit {}: {e}", u.id);
                return None;
            }
        }
    }
    let files = &cache.nets[&id];
    Some((id, if cache.bare { files.iter().map(scan::FileChange::bare).collect() } else { files.clone() }))
}

/// The background read of repositories on other machines: each unit's commits and work,
/// and each repository's tree, into `shared`. Whether anything changed, and whether a
/// machine could not be read (then it is tried again soon).
pub(in crate::server) fn refresh_remote(state: &core::State, cache: &mut Cache) -> (bool, bool) {
    cache.refs.clear();
    cache.worktrees.clear();
    cache.heads.clear();
    cache.looks.clear();
    (cache.recomputed, cache.reused) = (0, 0);
    let (mut changed, mut skipped) = (false, false);
    let remote: Vec<&core::Unit> = state.units.iter().filter(|u| u.machine.is_some() && u.has_code()).collect();
    // Each machine looked at once: its repositories' refs, work trees and HEADs, and the work
    // trees its units were read in; one whose look fails is not read, as one not reached.
    let mut unread = BTreeSet::new();
    for m in remote.iter().filter_map(|u| u.machine.as_deref()).collect::<BTreeSet<_>>() {
        let Some(at) = cache.runner(Some(m)) else { continue };
        let on: Vec<&&core::Unit> = remote.iter().filter(|u| u.machine.as_deref() == Some(m)).collect();
        let repos: Vec<std::path::PathBuf> = on.iter().map(|u| u.repo.as_str()).collect::<BTreeSet<_>>().into_iter().map(Into::into).collect();
        let trees: Vec<std::path::PathBuf> = on.iter().filter_map(|u| cache.kept_work.get(&u.id).map(|((_, d), _)| d.clone())).collect::<BTreeSet<_>>().into_iter().collect();
        match scan::look(&at, &repos, &trees) {
            Ok(look) => {
                // A repository with replace refs (`git replace`) may show a blob as another, which
                // no look of its work trees sees; one whose refs were not read may have them: its
                // work trees get no look, so they are read as before every round.
                let mut replaced = BTreeSet::new();
                for (r, l) in repos.iter().zip(look.repos) {
                    if l.refs.as_ref().is_none_or(|refs| refs.keys().any(|k| k.starts_with("refs/replace/"))) {
                        replaced.insert(r.to_string_lossy().into_owned());
                    }
                    let key = format!("{m}\0{}", r.display());
                    cache.keep_refs(key.clone(), l.refs);
                    cache.worktrees.insert(key.clone(), l.worktrees);
                    cache.heads.insert(key, l.head);
                }
                let plain: BTreeSet<&std::path::PathBuf> = on.iter().filter(|u| !replaced.contains(&u.repo)).filter_map(|u| cache.kept_work.get(&u.id).map(|((_, d), _)| d)).collect();
                let looks: Vec<_> = trees.iter().zip(look.trees).map(|(d, l)| ((m.to_string(), d.clone()), l.filter(|_| plain.contains(d)))).collect();
                cache.looks.extend(looks);
            }
            Err(e) => {
                tracing::warn!("machine {m}: {e}");
                unread.insert(m);
            }
        }
    }
    for u in remote {
        let Some(at) = cache.runner(u.machine.as_deref()).filter(|_| !unread.contains(u.machine.as_deref().unwrap_or_default())) else {
            skipped = true;
            // Not reachable (yet): what was read before the last restart, without texts.
            let stored = cache.stored.lock().unwrap();
            let known = stored.memo.get(&u.id).map(|m| m.hashes.clone()).unwrap_or_else(|| u.merged_commits.clone());
            let mut shared = cache.shared.lock().unwrap();
            if !shared.units.contains_key(&u.id) && !known.is_empty() {
                let commits = known.iter().filter_map(|h| stored.meta.get(h).map(|n| scan::Commit { id: h.chars().take(9).collect(), hash: h.clone(), subject: n.subject.clone(), date: n.date.clone(), author: n.author.clone(), task: n.task.clone(), merge: false, parents: vec![], base_merge: false, files: vec![] })).collect();
                let patch = stored.patch.iter().filter(|(h, _)| known.contains(h)).map(|(h, p)| (h.clone(), p.clone())).collect();
                shared.units.insert(u.id.clone(), (commits, vec![], patch, None));
                changed = true;
            }
            continue;
        };
        let (c, f, n) = read_unit(&at, u, cache, state.progress(u) == core::Progress::Ready);
        let p: HashMap<String, String> = {
            let stored = cache.stored.lock().unwrap();
            c.iter().map(|x| &x.hash).chain(u.earlier.iter().flat_map(|e| &e.commits).map(|x| &x.hash)).filter_map(|h| stored.patch.get(h).map(|p| (h.clone(), p.clone()))).collect()
        };
        let mut shared = cache.shared.lock().unwrap();
        // The same commits, read against the same base: which merges brought it in and the net change's ends too.
        let same = shared.units.get(&u.id).is_some_and(|(oc, of, op, on)| oc.iter().map(|x| (&x.hash, x.base_merge)).eq(c.iter().map(|x| (&x.hash, x.base_merge))) && *of == f && *op == p && on.as_ref().map(|x| &x.0) == n.as_ref().map(|x| &x.0));
        if !same {
            shared.units.insert(u.id.clone(), (c, f, p, n));
            changed = true;
        }
    }
    let repos: BTreeSet<(&str, &str)> = state.units.iter().filter(|u| u.has_code()).filter_map(|u| Some((u.machine.as_deref()?, u.repo.as_str()))).filter(|(m, _)| !unread.contains(m)).collect();
    for (m, r) in repos {
        let key = format!("{m}\0{r}");
        let before = cache.trees.get(&key).map(|(h, _)| h.clone());
        repo(Some(m), r, cache);
        changed |= cache.trees.get(&key).map(|(h, _)| h.clone()) != before;
    }
    (changed, skipped)
}

/// A unit's commits and its uncommitted work, read from git where its repository is: the
/// commits' texts only for those not read before, all in one go; none in a light build.
/// `ready`: the unit is ready to merge, so whether it looks squash-merged is looked at too.
pub(super) fn read_unit(at: &scan::Runner, u: &core::Unit, cache: &mut Cache, ready: bool) -> (Vec<scan::Commit>, Vec<scan::FileChange>, Option<NetRead>) {
    let started = std::time::Instant::now();
    let calls = scan::calls();
    let repo = Path::new(&u.repo);
    let (hashes, base_at) = match unit_hashes(at, u, cache) {
        Ok((hashes, merged, base_at)) => {
            // A spike is never merged: neither recorded so nor looked at for a squash.
            if merged && u.kind.merges() && u.merged.is_none() && !cache.merged_now.iter().any(|(x, _)| x == &u.id) {
                cache.merged_now.push((u.id.clone(), hashes.clone()));
            }
            if ready && u.kind.merges() && !merged && u.merged.is_none() {
                squash_check(at, u, cache);
            }
            (hashes, base_at)
        }
        Err(e) => {
            tracing::warn!("unit {}: {e}", u.id);
            (vec![], None)
        }
    };
    // Light: what each commit says is enough. Else their texts, those not read yet at once.
    let named = |h: &String, cache: &Cache| cache.stored.lock().unwrap().meta.get(h).map(|n| scan::Commit { id: h.chars().take(9).collect(), hash: h.clone(), subject: n.subject.clone(), date: n.date.clone(), author: n.author.clone(), task: n.task.clone(), merge: false, parents: vec![], base_merge: false, files: vec![] });
    let readable = cache.readable(at, u);
    let missing: Vec<String> = {
        let stored = cache.stored.lock().unwrap();
        hashes.iter().filter(|h| !cache.commits.contains_key(*h) && !cache.is_gone(u, h) && (!cache.light || !stored.meta.contains_key(*h))).cloned().collect()
    };
    if !missing.is_empty() && readable {
        match scan::commits(at, repo, &missing) {
            Ok(read) => {
                let had: BTreeSet<&String> = read.iter().map(|c| &c.hash).collect();
                let lost: Vec<String> = missing.iter().filter(|h| !had.contains(h)).cloned().collect();
                cache.found_gone(u, lost);
                let mut stored = cache.stored.lock().unwrap();
                for c in read {
                    stored.meta.entry(c.hash.clone()).or_insert_with(|| scan::Named { hash: c.hash.clone(), subject: c.subject.clone(), author: c.author.clone(), date: c.date.clone(), task: c.task.clone() });
                    cache.commits.insert(c.hash.clone(), c);
                }
                stored.dirty = true;
            }
            Err(e) => tracing::warn!("unit {}: {e}", u.id),
        }
    }
    // Light and bare: which files, not their texts (they are what makes a snapshot many
    // megabytes); not even copied.
    let bare = cache.light || cache.bare;
    let mut commits: Vec<scan::Commit> = hashes.iter().filter_map(|h| cache.commits.get(h).map(|c| if bare { bare_commit(c) } else { c.clone() }).or_else(|| named(h, cache))).collect();
    // Which merges brought the base in: against where the branch meets it now, so on the
    // copies shown, never on the commits kept.
    if let Some(b) = base_at.as_deref() {
        for c in commits.iter_mut().filter(|c| c.merge) {
            let key = format!("{}|{b}", c.hash);
            c.base_merge = match cache.brings.get(&key).copied() {
                Some(x) => x,
                None if !cache.readable(at, u) => false,
                None => match scan::brings_base(at, repo, c, b) {
                    Ok(x) => *cache.brings.entry(key).or_insert(x),
                    Err(e) => {
                        tracing::warn!("unit {}: {e}", u.id);
                        false
                    }
                },
            };
        }
    }
    let net = if cache.light { None } else { net(at, u, cache, &hashes, base_at.as_deref()) };
    // Links whose commit is not here any more, and commits of a branch the unit left (a
    // rebase gave them other hashes): told by patch ids, worked out once each (none: "").
    let stale = u.links.iter().any(|l| !commits.iter().any(|c| c.hash == l.hash));
    if stale || !u.earlier.is_empty() {
        let old = u.earlier.iter().flat_map(|e| &e.commits).filter(|c| c.patch_id.is_empty()).map(|c| &c.hash);
        let want: Vec<String> = {
            let stored = cache.stored.lock().unwrap();
            commits.iter().map(|c| &c.hash).chain(old).filter(|h| !stored.patch.contains_key(*h)).cloned().collect::<BTreeSet<_>>().into_iter().collect()
        };
        if !want.is_empty() {
            let found = scan::patch_ids(at, repo, &want).unwrap_or_default();
            let mut stored = cache.stored.lock().unwrap();
            for h in want {
                let id = found.get(&h).cloned().unwrap_or_default();
                stored.patch.insert(h, id);
            }
            stored.dirty = true;
        }
    }
    // Merged: its work tree's work is no longer the unit's; what was held of it goes.
    if u.merged.is_some() && cache.live.remove(&u.id).is_some() {
        cache.release(&u.id);
    }
    if u.merged.is_some() {
        cache.kept_work.remove(&u.id);
    }
    let files = if u.merged.is_some() || cache.light {
        vec![]
    } else {
        let key = format!("{}\0{}", u.machine.as_deref().unwrap_or_default(), u.repo);
        if !cache.worktrees.contains_key(&key) {
            let w = scan::worktrees(at, repo).unwrap_or_default();
            cache.worktrees.insert(key.clone(), w);
        }
        match cache.worktrees.get(&key).and_then(|w| w.get(&u.branch)).cloned() {
            None => {
                cache.live.remove(&u.id);
                cache.kept_work.remove(&u.id);
                vec![]
            }
            Some(dir) if u.machine.is_some() => remote_work(at, u, &dir, cache),
            Some(dir) => {
                // The files its commits changed: whether the work tree put one back is told by
                // its id where its text is not read (`changed_paths`).
                let ends: BTreeSet<String> = match &net {
                    Some((_, files)) => files.iter().map(|f| f.path.clone()).collect(),
                    None => commits.iter().flat_map(|c| c.files.iter().map(|f| f.path.clone())).collect(),
                };
                live_work(at, u, &dir, cache, ends)
            }
        }
    };
    let ms = started.elapsed().as_millis() as u64;
    tracing::info!(target: "perf", kind = "unit", unit = %u.id, machine = u.machine.as_deref().unwrap_or("local"), ms, git = scan::calls() - calls, commits = commits.len(), light = cache.light, slow = ms >= crate::common::config::defaults::SLOW_MS);
    (commits, files, net)
}

/// Another machine's uncommitted work in its work tree `dir`, which cannot be watched: what was
/// read last when this read's look of it (`scan::look`) is the one that read was made under,
/// else read again, whole. Unchanged rests on the look alone: the work tree's HEAD, its
/// `diff HEAD --raw`, its untracked files and git's id of what each of those files holds.
fn remote_work(at: &scan::Runner, u: &core::Unit, dir: &Path, cache: &mut Cache) -> Vec<scan::FileChange> {
    let at_dir = (u.machine.clone().unwrap_or_default(), dir.to_path_buf());
    let now = cache.looks.get(&at_dir).cloned().flatten();
    if let Some(now) = &now
        && cache.kept_work.get(&u.id).is_some_and(|(d, then)| *d == at_dir && then.as_ref() == Some(now))
        && let Some((_, files, _, _)) = cache.shared.lock().unwrap().units.get(&u.id)
    {
        return files.clone();
    }
    let mut known = scan::Known::default();
    match scan::live_with(at, dir, &mut known, &scan::Want::Texts) {
        Ok(files) => {
            // Kept for the look only where what was read is what it saw, and git gave every
            // committed text asked for.
            cache.kept_work.insert(u.id.clone(), (at_dir, now.filter(|l| !known.lacked && l.agrees(&files))));
            files
        }
        Err(e) => {
            tracing::warn!("unit {}: {e}", u.id);
            cache.kept_work.insert(u.id.clone(), (at_dir, None));
            vec![]
        }
    }
}

/// A local unit's uncommitted work in its work tree `dir`: as read last while the watcher
/// followed that work tree (since before that read) and saw nothing change there or in what
/// it is checked out against (`Cache::take_marks`), if that read had what this one needs;
/// else read again, without reading the files known by then again (`scan::live_with`), but
/// those the watcher named. A work tree not followed yet is registered first, so a change
/// after this read is seen. Texts (and line counts) in a build with texts (`code`), held for
/// the last few units so read (`Cache::hold_texts`); names only for the board, with the ids of
/// those among `ends` (the files its commits changed).
fn live_work(at: &scan::Runner, u: &core::Unit, dir: &Path, cache: &mut Cache, ends: BTreeSet<String>) -> Vec<scan::FileChange> {
    let texts = !cache.bare;
    let real = real_dir(dir);
    let followed = cache.follow(&real);
    if let Some(l) = cache.live.get(&u.id).filter(|l| followed.is_some() && l.followed == followed && l.dir == dir && !l.stale) {
        // For the board, the ids of the files its net change has now (a moved base adds some).
        if !texts && ends.is_subset(&l.ends) {
            return l.files.clone();
        }
        // Held texts answer a read with texts only; the board's missing ids are read below.
        if texts && let Some(files) = l.known.with_texts(&l.files) {
            cache.hold_texts(&u.id);
            return files;
        }
    }
    let mut l = match cache.live.remove(&u.id).filter(|l| l.dir == dir) {
        Some(l) => l,
        None => {
            let Ok((git, common)) = scan::git_dirs(at, dir) else {
                tracing::warn!("unit {}: cannot tell the git folders of {}", u.id, dir.display());
                return vec![];
            };
            Live { dir: dir.to_path_buf(), real, git: real_dir(&git), common: real_dir(&common), branch: u.branch.clone(), ..Default::default() }
        }
    };
    let touched = std::mem::take(&mut l.touched);
    l.known.forget(touched.iter().map(String::as_str));
    cache.read_live.push(u.id.clone());
    let want = if texts { scan::Want::Texts } else { scan::Want::Names(ends.iter().cloned().collect()) };
    let unhashed = |f: &scan::FileChange| f.after_mode != "000000" && f.after_id.bytes().all(|b| b == b'0');
    match scan::live_with(at, dir, &mut l.known, &want) {
        Ok(files) => {
            (l.followed, l.stale) = (followed, false);
            // A read with texts compares texts, not ids: the ids a names-only read took stay
            // with their files where those are the same; what has none is read again for them.
            let ids: HashMap<String, (Option<scan::FileStat>, String)> = l.files.iter().filter(|f| !unhashed(f)).map(|f| (f.path.clone(), (f.stamp, f.after_id.clone()))).collect();
            l.files = files
                .iter()
                .map(|f| {
                    let mut b = f.bare();
                    if let Some((stamp, id)) = ids.get(&b.path).filter(|(s, _)| unhashed(&b) && *s == b.stamp) {
                        (b.stamp, b.after_id) = (*stamp, id.clone());
                    }
                    b
                })
                .collect();
            if texts {
                let without: BTreeSet<&str> = l.files.iter().filter(|f| unhashed(f)).map(|f| f.path.as_str()).collect();
                l.ends.retain(|p| !without.contains(p.as_str()));
            } else {
                l.ends = ends;
            }
            // One that met a committed text git could not give is not kept: read again next time.
            if l.known.lacked {
                return files;
            }
            cache.live.insert(u.id.clone(), l);
            if texts {
                cache.hold_texts(&u.id);
            }
            files
        }
        Err(e) => {
            tracing::warn!("unit {}: {e}", u.id);
            vec![]
        }
    }
}

/// Whether a ready unit git does not show merged looks squash-merged (`scan::squashed`):
/// worked out once per state of its branch and base (the key of its commits), and kept in
/// `Shared::squash`, where the page and the service's reminder read it.
fn squash_check(at: &scan::Runner, u: &core::Unit, cache: &mut Cache) {
    let (key, known) = {
        let stored = cache.stored.lock().unwrap();
        (stored.memo.get(&u.id).map(|m| m.key.clone()), stored.squash.get(&u.id).cloned())
    };
    let Some(key) = key else { return };
    let found = match known {
        Some((k, f)) if k == key => f,
        _ => {
            // Its branch gone, or where its commits start not known: nothing to compare.
            let tip = cache.refs(at, u).and_then(|r| scan::tip(&r, &u.branch).map(str::to_string));
            let fork = cache.stored.lock().unwrap().seen.get(&u.id).and_then(|s| s.fork.clone());
            let (Some(tip), Some(fork)) = (tip, fork) else { return };
            let found = match scan::squashed(at, Path::new(&u.repo), &u.base, &u.branch, &fork) {
                Ok(f) => f.map(|(into, commit)| Squash { tip, into, commit }),
                Err(e) => {
                    tracing::warn!("unit {}: {e}", u.id);
                    return;
                }
            };
            let mut stored = cache.stored.lock().unwrap();
            stored.squash.insert(u.id.clone(), (key, found.clone()));
            stored.dirty = true;
            found
        }
    };
    let mut shared = cache.shared.lock().unwrap();
    match found {
        Some(s) => shared.squash.insert(u.id.clone(), s),
        None => shared.squash.remove(&u.id),
    };
}

pub(super) fn bare_commit(c: &scan::Commit) -> scan::Commit {
    scan::Commit { id: c.id.clone(), hash: c.hash.clone(), subject: c.subject.clone(), date: c.date.clone(), author: c.author.clone(), task: c.task.clone(), merge: c.merge, parents: c.parents.clone(), base_merge: c.base_merge, files: c.files.iter().map(scan::FileChange::bare).collect() }
}

/// Which texts a unit's commits, net change and uncommitted files have: its commits' hashes
/// (a commit never changes), its net change's ends (they change with the base, the commits
/// the same) and its uncommitted files' git entries (a mode changed alone changes it) and
/// what stands for their bytes.
pub(super) fn code_of(commits: &[scan::Commit], files: &[scan::FileChange], net: Option<&NetRead>) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for c in commits {
        c.hash.hash(&mut h);
    }
    net.map(|n| &n.0).hash(&mut h);
    // A work-tree file seen here stands for its bytes by its size and time, read or not (names
    // only, or texts), so the token is the same however much of it was read; one over ssh by
    // its text and the id `git add` would give it.
    for f in files {
        (&f.path, &f.status, &f.before_mode, &f.before_id, &f.after_mode).hash(&mut h);
        match f.stamp {
            Some(s) => s.hash(&mut h),
            // Its committed side is its id; a work-tree side with no stat (over ssh), its text.
            None => (&f.after, &f.after_id).hash(&mut h),
        }
    }
    format!("{:016x}", h.finish())
}

/// The commits of branches `u` left, each once, against `now`: those found again here, as
/// new hash → old short hash (a rebase), and those that are not here.
pub(super) fn earlier_commits(u: &core::Unit, now: &[scan::Commit], patch: &HashMap<String, String>) -> (HashMap<String, String>, Vec<core::SeenCommit>) {
    let mut again = HashMap::new();
    let mut gone: Vec<core::SeenCommit> = vec![];
    let mut seen = BTreeSet::new();
    for old in u.earlier.iter().flat_map(|e| &e.commits) {
        if !seen.insert(old.hash.clone()) {
            continue;
        }
        if now.iter().any(|c| c.hash == old.hash) {
            continue;
        }
        let old_patch = if old.patch_id.is_empty() { patch.get(&old.hash).cloned().unwrap_or_default() } else { old.patch_id.clone() };
        let same = |c: &&scan::Commit| {
            (!old_patch.is_empty() && patch.get(&c.hash) == Some(&old_patch))
                || (!old.subject.is_empty() && c.subject == old.subject && (old.date.is_empty() || c.date == old.date))
        };
        match now.iter().find(same) {
            Some(c) => {
                again.entry(c.hash.clone()).or_insert_with(|| old.hash.chars().take(9).collect());
            }
            None => gone.push(old.clone()),
        }
    }
    (again, gone)
}

/// The files a unit changes, as its code tree shows them with nothing picked (the page's
/// `wholeDelta`): its net change against its base (`net`) with its uncommitted work on top,
/// a file whose entry where the first of them starts differs from its entry where the last
/// ends; without a net change (git could not tell), its commits and uncommitted work taken
/// together (the page's `fileDelta`), a file there at neither end left out. An empty net
/// change is the unit's: its commits do not stand in for it. Uncommitted work's side has no
/// object id unless it was hashed (a file of the commits' read for its name, `live_work`), so
/// its text is compared, as the page compares it; one with neither counts as changed.
pub(super) fn changed_paths(commits: &[&scan::Commit], live: &[scan::FileChange], net: Option<&[scan::FileChange]>) -> BTreeSet<String> {
    let mut ends: BTreeMap<&str, (&scan::FileChange, &scan::FileChange)> = BTreeMap::new();
    let earlier: Vec<&scan::FileChange> = match net {
        Some(net) => net.iter().collect(),
        None => commits.iter().flat_map(|c| &c.files).collect(),
    };
    for f in earlier.into_iter().chain(live) {
        ends.entry(&f.path).and_modify(|e| e.1 = f).or_insert((f, f));
    }
    let gone = |first: &scan::FileChange, last: &scan::FileChange| net.is_none() && first.before_mode == GONE && last.after_mode == GONE;
    ends.into_iter().filter(|(_, (first, last))| !gone(first, last) && !same(first, last)).map(|(p, _)| p.to_string()).collect()
}

/// Whether a file is the same at two ends (the page's `same`): the same mode and object id;
/// for a side git has not hashed (uncommitted work), the same text, when it was read.
fn same(first: &scan::FileChange, last: &scan::FileChange) -> bool {
    let unhashed = last.after_mode != GONE && last.after_id.bytes().all(|b| b == b'0');
    // Without its text (read for its names only, or not readable) it is not known to be the same.
    first.before_mode == last.after_mode && if unhashed { last.after.is_some() && first.before == last.after } else { first.before_id == last.after_id }
}

/// git's mode for a side that does not exist.
const GONE: &str = "000000";
