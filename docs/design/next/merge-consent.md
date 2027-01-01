# next: no merge without the user's yes

A design, nothing built. Once built, its rules move into the files section 11 names and this file is removed.

"Ask me before every merge" is a text rule today: nothing checks it. The first version **refuses a `merge
request`** unless the user said yes to exactly this commit on this line, which the user can switch off for a
project, and **no longer says "ready to merge"** of a line that was never reviewed. A second step, if the user
wants it, shows a merge that went around the request. Only GitHub's permissions can stop one.

## 1. What changes for each role

| Who | Today | Then |
|---|---|---|
| The user | Asked if the teamlead thinks of it, in a gate of any kind | Asked for each commit of a line to be merged, in a gate that names it, with a fixed yes and no. Can switch that off and on for each project |
| Teamlead | May request a merge of any commit of a closed line | Reads in its brief whether the project needs the yes. If so, or if the user asked to be asked, makes a merge gate, waits for the yes, then requests. A refusal says what to do |
| Manager | Answers "wait" or "merge now" | The same. While the switch is on, every new request has the user's yes |
| Worker | Cannot request a merge | Nor make a merge gate |

## 2. The rules

**A merge gate** is a gate of a new kind, `merge`. It names one full commit id, never changed. Its answers are
workriver's, not an agent's: **yes** (stored as the gate result `done`) and **no** (`problem`, with a note).

**The switch.** Each project has one: whether a merge needs the user's yes. It is on until the user turns it
off. **In the first version it decides one thing: whether a new request is taken when its line and commit have
no merge gate.** A gate can be made, and counts, on or off; a dropped one is as none:

| The gate for this line and commit | `merge request` | Another merge gate |
|---|---|---|
| None | **On: refused. Off: taken** | Made |
| No answer yet | Refused | Refused |
| No | Refused | Made |
| Yes | Taken, a retry too | Refused |

**No merge gate is made while a request for this line and commit is outstanding**, neither withdrawn nor with a
result, so that a no never stands beside a live request. **Both commands compare records and guess nothing**,
and read them and the switch in the transaction that writes. A yes in another kind of gate or in the
conversation does not count. Today's checks stay.

**Turning the switch changes no other record and tells nobody.** A request already made goes on. A waiting gate
blocks while it is there; the teamlead may drop it: then an earlier no holds, or else the switch. **An answer is
for one line**: switched off, the same change on another is not checked. The rules below always hold.

**The yes is for what the user was shown.** While a line has a merge gate that is not dropped, its branch and
base cannot be changed, also when it is closed or opened again: another target is a new line. A request names
the line's own branch. The target branch may move on. The user alone can move the repository's source (W3); no
rule looks at that. **Taking a yes back** is telling the team, which withdraws the request; nothing enforces it.
Ending an open line (W41) only stops new requests. A dropped line gets no merge gate and no request.

**The order**: take the target branch in, open the pull request where the repository wants one, pass the checks
and reviews on that commit, ask, close the line, request, merge that commit. If the target branch moves after
the yes, the agreed commit is merged as it is. It is taken in again only on a conflict or where the repository
demands it, which makes a new commit. A closed line can be given a gate.

**Does the exact match ask too often?** A base that moves asks nothing new. In this repository's public history
41 of the 71 direct merges into `next`, the former integration branch, took in a branch behind it, and none of
83 takings-in of the base and of 345 merge commits held a change made by hand. **The price**: two changes that
git joins are first tested together by the run on the push (question 2). So [code.md](code.md) section 6's
proposal that GitHub demand a branch "up to date" goes: with it, all that lands after a yes asks again.

## 3. The records: one new column

| Record | Where | Why it serves |
|---|---|---|
| The gate's kind | `task.subkind` = `merge` | A text checked in `work/kinds.rs`; the schema has no list |
| Its commit | `task.reviewed_sha` | A full id, null for every gate today. The index `task_reviewed` (line, commit, state) is the very lookup. The queries of reviews name their kinds, so a gate does not enter them. Yes, no and the note are stored as a `test` gate's |

**The switch is a column, `project.merge_yes`: `user` or `none`**, as `intent.findings`, also the user's alone
to say, is one of `intent`. One statement adds it, as the last column, which the check at opening wants: `ALTER
TABLE project ADD COLUMN merge_yes TEXT NOT NULL DEFAULT 'user' CHECK (merge_yes IN ('user', 'none'))`. Every
project gets `user`. It is its own schema version ([data.md](data.md) 5), the next after the project rules'.

**One way to say which commit**, for a gate, a review, a check and a merge: **the full id, 40 or 64 lowercase
hex digits, checked by `work::require_commit`, with its line, compared as text.** Never a branch, a short id or
a pull request's number. A row shows its first eight characters; where something is decided it is whole.
Reviews, tests and merge gates have it in `task.reviewed_sha`, merges in `merge_request.head_sha`; a recorded
check needs a nullable `evidence.commit_sha`, in its own change. New options are called `--commit`.

## 4. Commands, refusals and messages

`workriver task add INTENT --line LINE --kind gate --gate merge --commit SHA --title TITLE --file FILE`, with
`--after REVIEW` as for any gate. `task show` prints `Asks about commit: SHA`. Switched off, and with no earlier
no for this line and commit, `task add` also prints, for a team with an older brief: `This project needs no yes
of the user's. If the user did not ask to be asked, drop this gate and request the merge.`

| Refused | The text |
|---|---|
| A merge gate without a commit | `T5: a merge gate names the commit it asks about: --commit SHA, the full id` |
| A short or wrong id | `the commit to merge must be a full id (40 or 64 lowercase hex digits)` |
| `--commit` on anything else | `T5: only a merge gate takes --commit` |
| On a spike's line | `T5: BRANCH is a spike's branch; a spike is never merged` |
| On a dropped line | `T5: line N is dropped: nothing of it is to be merged` |
| With `--blocks` | `T5a: a merge gate is not put before a task: give it --line` |
| A gate for this commit has no answer | `T5: gate GATE already asks about SHA on line N: workriver task show GATE. To ask in another way, drop it first` |
| A yes for this commit, also with a request outstanding | `T5: the user already said yes to merging SHA on line N, in gate GATE. Request the merge, unless a request for it is open already` |
| No yes, and a request for this commit is outstanding | `T5: merge request REQUEST for SHA on line N has no result. Withdraw it before you ask: workriver merge withdraw REQUEST` |
| `line edit` of the branch or base | `T2: line N has merge gate GATE, so its branch and base stay as the user was shown them. For another target make a new line; a gate without an answer can be dropped` |

`merge request` without a yes for this commit, the first that applies, and with another branch:

| The records | The text |
|---|---|
| A gate for it has no answer, whatever it waits for | `T12: gate GATE asks about SHA and has no answer yet: workriver task show GATE. Request the merge only after a yes` |
| A no | `T12: the user said no to merging SHA on line N, in gate GATE: workriver task show GATE. Do what the note asks; only if the merge is still wanted, ask with a new merge gate: workriver guide merge` |
| Switch on: a yes of this line for another commit | `T12: the user's yes in gate GATE is for another commit of line N, not for SHA. Ask about SHA: workriver guide merge` |
| Switch on: none | `T12: this project needs the user's yes, and the user has not been asked about merging SHA on line N. Ask with a merge gate: workriver guide merge. If that guide names none, update workriver on this machine` |
| `--branch` is not the line's | `T12: BRANCH is not the branch of line N, which is OWN` |

**The answer** reaches the teamlead as messages do today: workriver's own line above the text, so that no text
can pass for it, and it replaces the general hint to add a task. Ids only, no command to copy.

- Above, after a yes: `Next: close the line if it is open and request the merge (workriver guide merge). Merge
  that commit as it is, also when the target branch has moved. Take that in only on a conflict or where the
  repository demands it, and ask again then.` After a no: `Next: do what the note asks. Only if the merge is
  still wanted, ask with a new merge gate; no merge of this commit on this line can be requested before a yes.`
- The text: `The user agreed to merge SHA on line LINE, in gate GATE.` or `The user did not agree to merge …`.
  Then, apart, `The user's note:` and the note.

**The brief** of manager and teamlead (`Merge requests`), on: `Each new merge request needs the user's yes in a
merge gate for its commit. Requests already made go on.` Off: `A new merge request without a merge gate needs no
yes of the user's. A no already given holds until a yes to a new gate. A merge gate is made if the user asked to
be asked, or after a no if the merge is still wanted. It blocks while it waits; the teamlead may drop it.`

## 5. The page

**The gate stands alone**: the user decides without opening the conversation. The upper part is workriver's
record, which no agent's text can change: what it is about and what the reviews found. The middle is the
teamlead's: what changes for the user, what was checked, what could go wrong, the pull request's link (workriver
knows none), a recommendation. The help of `--gate merge` asks for these five. The answers are workriver's.

```
#7 Merge · waiting for you · CSV export keeps empty columns
 Merge      feat/csv-export  into  main         (shop-server)
 Commit     3f9c2a7184d05be6c1f7a90be2d4416f0c83d5a9
            the head of its branch, as last copied
 Before     you said yes to c07e5512 in #3. Since then, 2 commits:
            8b1d44e0 Take main in · 3f9c2a71 Keep the header of an empty file
 Reviewed   review #5 · tests #6                (this commit)
 Findings   0 open · 3 accepted, all handled    (the whole line)
 ── the teamlead's ───────────────────────────────────────────
 What changes for you: …   Checked: …   Could go wrong: …
 Pull request: …           I recommend: yes, because …
 ─────────────────────────────────────────────────────────────
 (•) Yes    The team may request the merge of exactly this commit
            into main, also after a failed try, and of no other.
 ( ) No     The team may not, until you say yes to a new gate.
            The teamlead gets your note, which is needed.
 Note [                                          ]   [ Submit ]
```

**It claims only what it knows.** Under the commit stands one of three: "the head of its branch, as last
copied"; "the head last copied is another: ID"; "could not be verified in the copy", for everything else. When
the line has an earlier yes for another commit, the gate names it. A link is there only for a commit the copy
lists and can read, of the line as defined now; the commits since that yes only when it lists both, in order,
else "the commits between them cannot be shown". In "needs you" the gate's row shows the commit, and section 6's
message says: "Line 2's last copied change is in its base on machine M; no yes of yours 3f9c2a71".

**It reads** what a merge request shows today (`merges::Shows`), now for a gate's commit too, the line's earlier
yes, new in a gate's detail, and the line's copy (R17). `GateNeed` gets the commit. **"Ready to merge"**: an
open line, no spike, with everything delivered and decided but no delivered review of a commit says **"done, not
reviewed"** (「做完了，没有审查过」): a fourth `Standing`, one more case in the query `STANDINGS`. Tests, a merge gate and
a review of a document are no such review. It only informs: no request is refused for it.

**The switch** stands in the project's settings, under "General", and a press saves it. Turning it off asks
once, for a merge cannot be taken back; turning it on does not.

```
 合并前必须经你同意                                            [ 开 ]
 新申请的合并，要先在「合并」关卡里得到你的同意。已经申请的照常进行。
 ── 关掉时 ──  关掉「合并前必须经你同意」？
 没有「合并」关卡的新申请不需要你同意，但你答过「不同意」的，仍要等你同意。已经申请的
 照常进行。还在等你回答的「合并」关卡会拦住那次合并，团队可以放弃它。 [ 取消 ] [ 关掉 ]
```

| | English | 日本語 |
|---|---|---|
| The switch | Merges need your yes | マージにはあなたの同意が必要 |
| On | Each new merge request needs your yes in a merge gate. Requests already made go on. | 新しいマージ依頼には、「マージ」ゲートでのあなたの同意が必要です。すでに出された依頼はそのまま進みます。 |
| Off, and after the question 'Turn off "Merges need your yes"?' (「マージにはあなたの同意が必要」をオフにしますか？) | New merge requests without a merge gate do not need your yes, but a version you said no to still does. Requests already made go on. A merge gate still waiting for you blocks its merge; the team may drop the gate. | 「マージ」ゲートのない新しいマージ依頼に、あなたの同意は不要です。ただし、あなたが「同意しない」と答えたものには、引き続き同意が必要です。すでに出された依頼はそのまま進みます。回答待ちの「マージ」ゲートはそのマージを止めますが、チームはゲートを取りやめることができます。 |

## 6. The second step: a merge that went around the request

Only if the user wants it (question 3) and the switch is on. **The rule: a machine finds an open line's last
copied change in its own base, with no yes for the two.** The user is told once, in the intent's channel.

**What a machine observes.** It looks at its lines in its own clone at each end of an agent's turn and every
five minutes, and already finds when a branch is in its base, or in the base's upstream as last fetched: it then
keeps the last change it copied. It only has to say so, by an optional `merged: COMMIT` in `Arrived`, the head
of that change. No new reader, fetch or login; any remote; no proof of a push.

**A report counts only if**
- it comes on the machine's live connection, for a line and its end as in the list it has now (checked today);
- its commit is exactly the head the service's own copy holds for the line, of a change that is not empty;
- this line and commit have no yes, and no request but withdrawn or failed ones (an unchecked one counts too);
- the switch is on, the line open, that machine's and defined as its copy: checked again in the unit that posts;
- nothing was said of this line and commit yet (the system message's `draft` key).

Any other is ignored and uses up nothing. The teamlead is not prompted; "mark read" settles the message. **It
misses** work put straight on the base; a squash or a rebase; a line closed, or a branch deleted or moved on,
between the merge and the next look; a merge not fetched on that machine; what was merged before the first copy.
**It speaks without need** when the user merged an open line's branch by hand, when it went in through another
line's, when it was never pushed or the switch was off, or when the yes is for a later commit.

**What the history can say.** Nothing in git tells who merged (one identity made 289 of the 290 first-parent
commits of `main`) or whether the user agreed. Counted up to version 0.2.0 as if each merged branch had had its
yes, the wider rule, "every commit without a yes", lists 2 of the last 39 changes of `main` and 13 of its last
62, 11 of them put straight on it. The rule above lists none: **git cannot say** how often it is right.

## 7. Permissions

| Row | Change |
|---|---|
| W2 | `project edit`: also `merge_yes`. The user alone, as today: an agent's token is refused, and there is no command for it |
| R2, R18 | The project and the brief of its manager and teamleads say it. A worker's brief does not |
| T2 | `line edit`: not the branch or base of a line that has a merge gate not dropped |
| T5 | A merge gate names its full commit, which no other task does; not on a spike's or a dropped line, nor while a request for the two is outstanding (`work` asks `merges`, in the same write); else as the table of section 2 |
| T5a | Not a merge gate. So a worker cannot make one |
| T12 | Also: the table of section 2, read with the switch in the transaction that writes the request; the branch is the line's |
| W26 | None: the user alone answers, by the page's session |
| M10, new, second step | A machine's answer about a line's copy (`Up::Code`, which has no row today): who, the machine's live connection; for what, a line of the list it has now; `merged` only as section 6 says |
| X26, new, second step | Tell the user of it: one system message, no agent prompted, once for each line and commit; the line's facts checked again in the unit that posts |

Commit, yes and line come from records, never from a text: a harmless title does not hide the commit. A machine
that lies in `merged` can cause or hold back a message about a head it copied, nothing else.

## 8. The guides

On `main` they hold 2,700 words of 2,700. 103 go, 101 come, **2,698** are left. In brackets: words, limit.

| Guide | Goes | Comes | Words |
|---|---|---|---|
| `review` | "For the user's check of a change, make a gate after the review." (13) | nothing (0) | 246 → 233 (300) |
| `manager-work` | "If the user wants to check a change before merge, say in the brief that the teamlead makes a gate for the user to check the candidate." (27) | "Your brief says whether new merges need the user's yes." (10) | 398 → 381 (400) |
| `merge` | "If the user asked to check the candidate, wait for the user to answer the gate done before requesting a merge. Close the line with a handoff and request a merge of the candidate commit."; "agent instructions say (a PR first, CI), or else" (44) | "Take in the target and pass the checks, in a PR where required. If the project needs the user's yes, or the user asked to be asked, await a merge gate's yes for each exact commit. Close the line with a handoff and request the merge."; "agent instructions say, or else"; the example `workriver task add "$I" --line "$L" --kind gate --gate merge --commit "$SHA" --title "$TITLE" --after "$REVIEW" --file "$CHECK"` (69) | 323 → 348 (350) |
| `plan` | "decide confirms a design or another choice." (7) | "decide confirms a design or another choice, merge allows one." (10) | 520 → 523 (540) |
| `manager` | "Include any user check before merge as a gate the teamlead makes." (12) | "Put any check the user asks for before merge in the brief." (12) | 58 → 58 (58) |

`tests/entry/guides.rs` changes with them. The project rules' design edits `manager` and `manager-work` too:
count again with both in. **This repository's own steps** go into code.md section 6, not into a guide: a draft
pull request; when the work is done, `main` taken in and marked ready; ask once `whole-suite` is green on that
commit; on "merge now" `gh pr merge --merge --match-head-commit SHA`.

## 9. Installing it over merges under way

- **A request made before the upgrade**, as one made with the switch off, is not checked afterwards: its result
  and its withdrawal go on as before, and the manager may say "merge now" to it without a yes.
- **A yes given in another kind of gate** does not count: if the switch is on, the user is asked once more.
- **Running teamleads** have the old guide and learn of this from the refusal. **The data service is upgraded
  first, then every machine**: an older command line has no `--gate merge`, and its brief no word of the switch.
- **No way back with this data**: an older program refuses a newer file (`SchemaTooNew`, `store/database.rs`). A
  copy of the data directory made before the upgrade serves only to go back at once (machines.md 7.3).

## 10. Tests

- **Request**: each refusal, word for word; a yes; a no, then a yes on a second gate; the same commit on another
  line; a gate whose predecessor is under way, or was dropped; a yes in another kind of gate; a gate on a closed
  line; a line opened again with a request pending, or dropped while its gate waits; an older request done.
- **The switch**: each row of section 2's table, on and off, and turned there, also with a request pending; off,
  then the gate dropped, with and without an earlier no; off, the same commit on another line; an agent refused;
  both briefs, also without the field; an older file opened: all on; the page asks once.
- **Gate**: each refusal of section 4; a request outstanding, in both orders of the two writes and an older one,
  then withdrawn or failed: made; the printed line: off, but not after a no, nor on; a worker and a manager
  refused; `line edit` while it waits, after a yes, after closing and opening again, to the same value (passes).
- **The answer as delivered**, not only as stored; a branch with spaces and shell signs is in no part of it.
- **Page**: each thing section 5 lets it say; a rebased branch. **Standing**: no review, a dropped one, one of a
  document, tests only, a merge gate only, a delivered one, a spike. **Guides**: words, sentences, examples.
- **The second step**, in temporary repositories: a merge commit, a fast-forward, each case of section 6;
  another id, an old list, another machine's line, a line changed before the post; said twice.

## 11. The first version, and what is left out

**First**: sections 2 to 5 and 8, the switch and the check together, and what requests merges today:
- **The product case** (`claude.ts` in `frontend/web/case`, product-path.md): a merge gate once the commit is
  known. Its browser drivers `product-path.case.ts`, `second-machine.case.ts` and `drill.ts` answer it, the
  drill the resolved commit's too, before it waits for the third result.
- **`tests/entry/whole_path.rs`**: a gate and a yes for each of its two lines; its `test` gate alone is refused.
- **The seed** (`src/dev/seed`): a gate and the user's yes by the same functions; the request names the line's
  branch, not a made-up one. **Tests that request directly**: their setup turns the switch off; their requests
  name the line's own branch; `merge` joins the lists of gate kinds.

**Second**, if wanted: section 6. Left out: a choice by branch; walking the base; squashes; a fetch by
workriver; checking `merge done` against git; an act that takes back a yes; pull requests as records; diffs.

**The documents.** README 5.6: "whether the user is asked first" leaves "Not enforced"; "workriver does not look
into git" holds for `merge done` only, from the second step on, as does machines.md 5.5's "Whether a merge was
made is not asked". agents-cli.md 5.1 (`manager`), 6 (the brief) and 7 (that gate is a merge gate). code.md 6:
section 8, and "up to date" goes. Also data.md 6.1, permissions.md, page.md, task-panel.md 2.16. **They differ
from the code today**: data.md gives `evidence` a commit, which the table has not; README 5.6 words the refusal
of a spike otherwise; permissions.md has no row for `Up::Code`.

## 12. Questions for the user

**1. The switch for each project: on at first, and for the right thing?**
On, workriver refuses a new merge request unless you said yes to that version. Off, without a merge gate (a
team's question to you about one version), teams request without asking. Requests already made go on. Only you
turn it, on the page, for the whole project, `main` and `next`.
- **On at first, for new projects and for those you have at the upgrade (recommended).** *Cost*: one answer from
  you for each version to be merged; at the pace of `next`, 72 pull requests in 5.3 days, about 14 a day. *What
  follows*: no project is left out by oversight. Where it is too much, one press and a confirmation turn it off.
- **On for new ones, off for those you have.** *Cost*: in yours no merge without a merge gate needs your yes, as
  today, until you turn it on in each. *What follows*: nothing changes for work under way.
- **Off for both.** *Cost*: no merge without a merge gate needs your yes. *What follows*: you turn each one on.

On or off, a merge gate that waits for you blocks its merge while it is there. The team may drop it: then an
earlier no of yours holds, or else the switch decides. With the switch off you can ask a team to make a merge
gate for one version: workriver checks it once it is made, and your message alone blocks nothing. Your answer is
for one version of one piece of work and its one target: with the switch off, the same change brought as other
work is not checked. After a yes and a failed merge the team may request again. A no lasts until you say yes to
a new gate. You take a yes back by telling the team, which withdraws its request; nothing enforces that. Ending
open work on the page only stops new requests. After the upgrade an older workriver cannot open your data.

**2. You say yes, and then other work lands on `main` before the merge. Is your yes still good?**
A team can merge what you agreed to as it is, or first add the newer work, which makes another version. Of the
71 direct merges into `next`, 41 went in while newer work was already there; git does not record whether it came
after a yes. In 345 merges nothing was fitted together by hand, which does not prove that it always worked.
- **Yes, for exactly the version you agreed to (recommended).** *Cost*: that version and the newer work are
  first tested together after the merge, so a clash would be found on `main`. *What follows*: with the switch
  on, you are asked again only if the version itself changes: a fix, or a conflict. GitHub's rule "must be up to
  date before merging" has to stay off, or you are asked again each time other work lands first.
- **Yes, also with the newer work added.** *Cost*: your yes covers a version you were not shown, and workriver
  has to prove that nothing else was added, which is easy to get wrong. *Gained*: both are tested together
  before the merge. *What follows*: that check is designed first, so the protection comes later.

**3. If an agent merges past workriver, without asking, do you want to be told?**
workriver can refuse a request, but not stop an agent that merges by itself. You agreed to a list of every
change on `main` without your yes. But your changes and an agent's carry the same name, so no list can tell them
apart. Had every merge had your yes, it would still name 2 of the last 39 changes up to version 0.2.0, both
small housekeeping. How often the message below would be right, the past cannot show.
- **One message when open work is found in its target, `main` or another, without your yes (recommended).** One
  of your computers looks there for the version it last copied. *Cost*: it misses direct changes to the target,
  merges that rewrite the commits, a merge that computer has not fetched, work merged before its first copy, and
  work closed, or its branch deleted or moved on, before the check. It speaks without need when you merged the
  work yourself, it came in with other work, the merge was never sent from that computer, the switch was off
  then, or your yes is for a newer version. It is silent if a team requested that version's merge, unless the
  request failed or was withdrawn. *What follows*: it is built second, only for projects switched on.
- **The full list.** *Cost*: each change you make yourself is listed until you press it away, and it needs a
  change of the database and regular access to GitHub with your login. *Gained*: it misses less. *What follows*:
  it gets a design of its own; the refusal is built meanwhile.
- **Nothing.** *Cost*: a merge past workriver is not pointed out to you. *What follows*: only the refusal is
  built. It stops a request through workriver, nothing else.
