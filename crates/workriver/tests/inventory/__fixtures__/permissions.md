Built permissions tables from 58f3f91, still the copy of the built tables: services.md §11.3's U10 took out W19, W20, W21 and W31 and the paragraph on W19-W21, and T13a and R9 are as docs/design/next/permissions.md has them. Step 4 (a) took out W35, L5, the peer calls of 7.2 (P0 to P12), X4, X15, X20 and X21, which no code performs; step 4 (d) took out the peer principal, and with it the words of R11, R13, R16, R17 and R20 that named a peer call; X7, X8, S6, W33, W34, X9, X13 and X22 say what the code does since step 3. A project's approval mode stopped being a setting (every agent starts under `auto`): W4 is gone, and W2 and R2 no longer name approvals. Step 4 (h) wrote W25, W29, X1, X5, X6, X7, X10, X11, X12, X23, X25, S1, S2, S5, S6, S7 and section 7.1's paragraph on a delivery's state as docs/design/next/permissions.md has them and took out X8, since delivery is given and stated: no row waits for a holder, none ends moot, nothing is handed, and a sidecar's `entry` is S5's one notice. A2 aligned S1 and X19 with docs/design/next/permissions.md: requests arrive through live and replayed notices. The step that builds the rows that design names and these do not switches the tests back to docs/design/next/permissions.md and deletes this copy. W36 (the user decides a finding) and W37 (findings put off) were added with their steps.

## 3. Writes on the page machine (project stream)

All require the state "page machine, serving". Agents here are managers.

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| W1 | `project add` | project.make · the new project | user | — | — |
| W2a | Move the manager | agent.machine · the project's manager | user | — | closed or stopped, different active machine, connected with the configured programme |
| W2 | `project edit` (title, models) | project.edit · the project | user | — | not archived |
| W2b | Save one of the project's three texts of rules (page alone) | rules.save · the project | user | — | project open; `on`, the version the user started from, is the one in force of that text, else `projects.rules_changed` with the version that is. At most 16 KiB as JSON (`projects.rules_too_long`), after the one normal form ([data.md](data.md) 6.1). The same text as in force writes nothing, tells nobody and leaves an open suggestion open. Who is told: [chat.md](chat.md) section 7 |
| W2c | `rules propose`: a suggestion of a whole new text, and why | rules.propose · the project | manager | its project | project open; `after`, the newest number of that text the manager knows of, suggestions included, is the highest there is, 0 with no row, else `projects.rules_changed` with the highest. Bound and form as W2b's; refused when the text is the one in force (`projects.rules_same`). An open suggestion for the same text no longer stands. Kept while the machine is cut off as any command: its `after` refuses it when a newer text came first |
| W2d | Accept or decline a suggestion (page alone) | rules.answer · the suggestion | user | — | project open; the suggestion is open, else `projects.rules_answered` or `projects.rules_outdated` |
| W3 | `project repo add`, `project repo edit`, `project repo remove` | project.repository · the repository (its project) | user | — | add: the name is free in that project, **is not `.local` and does not end in `.worktrees`**; a remote URL, or a local path with its machine. **The name is not changed afterwards** (the places follow from it). edit of the source, and remove: no line in that repository is open, **as synced here** (a line made on a team's machine while the change was on its way is shown as a crossing, not refused after the fact) |
| W5 | `project archive` | project.archive · the project | user | — | open |
| W6 | `project start-again` | project.start_manager · the project | user | — | its manager is closed or stopped |
| W7 | `machine add`, `machine remove` | machine.register · the machine | user | — | — |
| W8 | `intent add` | intent.make · the new intent in a project | user; manager | its project | project open |
| W9 | `intent edit` (title, goal, brief, size) | intent.edit · the intent | user; manager | its project | draft or delegated |
| W10 | `intent edit --lead-harness/--lead-model` | intent.lead_model · the intent | user; manager | its project | draft |
| W11 | `intent rank` | intent.rank · the intent | user; manager | its project | draft or delegated |
| W12 | `intent delegate --machine` | intent.delegate · the intent and the machine | user; manager | the intent is in its project | draft; the machine registered and active. (Nothing about repositories is checked here: which ones an intent needs is not known yet; T2 refuses a line in a local-path repository of another machine) |
| W13 | `intent start-again [--reopen [--machine M]]` | intent.start_team · the intent | user; manager | its project | **Without `--reopen`**: delegated; the team is neither `finished` nor `stopped`. user: the team is `failed`, or its teamlead is closed or stopped. **manager: the same, except when the close row of the teamlead's present start (the user's first) is the user's, whatever the team's state**. A request that crosses a finish or a stop is recorded and starts nothing (X1). **Refused when the intent's machine is `removed`**, with the reason, the way out (W15 `intent supersede`, then W12 for the successor) and that work not pushed stays on the removed machine ([services.md](services.md) 6.5). **With `--reopen`** (README section 5.2): delegated or done; the team `finished`; the project open; user and manager alike, whoever closed the teamlead. The intent's machine not `removed`, or another one with `--machine`: active, connected, with the teamlead's harness, and the teamlead closed or stopped with no close owed. In one write the intent is `delegated`, the team `working`, `start_try` raised and the teamlead told; with another machine also the teamlead moved as W2a moves a manager, and the intent's ended lines left behind ([data.md](data.md) sections 2 and 6.1) |
| W14 | `intent abandon` | intent.abandon · the intent | user; manager | its project | draft or delegated. A delegated one: a message in the intent's channel to the teamlead, in the same transaction |
| W15 | `intent supersede` | intent.supersede · the old intent and the new one | user; manager | its project | the old one draft or delegated; one transaction abandons it with W14's message and makes its successor with a new id and the same display number. Task numbers in the new intent begin at 1 |
| W16 | `intent split` | intent.make with `split_from` · the new intent, the source | user; manager | its project | the source delegated; the new intent gets a new display number |
| W17 | `intent done` | intent.done · the intent and its team | user; manager | its project | delegated; README section 5.1's conditions. Without a note, the one it has stays |
| W18 | `todo add` (title, text, size), `todo edit`, `todo rank`, `todo archive`, `todo restore` | todo.write · the to-do | user; manager | its project | project open; edit, rank, archive: the to-do `open`; restore: the to-do `archived` (decision 135), back to `open` at the end of the order |
| W18a | `todo start` | todo.start · the to-do, and the new intent in its project | user; manager | its project | the to-do `open`; W8's state. **One transaction**: the intent as W8 makes it, with the to-do's title, text (as the goal) and size; the to-do `started`, naming it; the record card in the project channel (decision 134) |
| W22 | `chat post` (the user, from the page) | chat.post · the place; the one recipient | user | — | the place exists; an intent channel only when delegated; the recipient is in that channel |
| W23 | `chat post` (a manager) | chat.post · the place; the one recipient | manager | the project channel of its project, or an intent channel of its project | as W22. With no place given: only when the daemon knows the delivery that started this turn; else an explicit place is required |
| W24 | mark read | chat.mark_read · the place (channel and root) | user | — | the page machine given, number and machine, is the present one |
| W25 | take back | input.void · the message | user | — | a message written by the user. The unit sets `void_at` and decides nothing: the message is given again, and its entry's statement says whether it was taken back or had begun ([delivery.md](delivery.md) section 7; decision 173). The page offers it for a waiting message only (the user's decision 111) |
| W26 | answer a gate | gate.answer · the gate task as synced | user | — | the gate shows `waiting` here |
| W27 | answer an approval | approval.answer · the approval as synced | user | — | it shows `pending` here |
| W28 | stop a turn | agent.order_stop · the agent, generation, turn | user | — | the agent row is here |
| W29 | close an agent | agent.order_close · the agent, start | user | — | Also while the agent is `starting`: the close waits as a delivery, is given when the start binds, and the sidecar closes at once; if the launch fails the machine service carries it out ([delivery.md](delivery.md) R8; the user's decision 86; no refusal, and the page does not disable Close) |
| W30 | end leftover processes | process.order_sweep · the machine and the named processes | user | — | the list is not empty |
| W32 | attach a file to a post | attachment.add · the message being posted | user; manager | as W22, W23 | in the post's transaction |
| W33 | `harness detect` ("detect again") | harness.detect · a machine | user | — | the machine registered; nothing carries it out yet |
| W33a | Remove a harness | harness.remove · one machine and harness | user | — | active machine, registered harness |
| W34 | `harness check` (the behaviour test) | harness.check · a machine and a harness | user | — | that harness is installed there; nothing carries it out yet |
| W36 | the page's decision on a finding | finding.decide · the finding | user | — | not scheduled, done or dropped |
| W37 | findings put off, on the page: done together, or dropped | finding.put_off · the findings, their intent | user | — | done together: deferred, of one intent under way; dropped: deferred or scheduled, with a reason |
| W38 | a task dropped, on the page | task.drop · the task | user | — | intent under way; not done; with a reason |
| W39 | an addition, on the page, to what a task asks or to a finding | task.note · the task | user | — | a task not done; a finding at any time |
| W40 | a commit linked to a task by hand, or taken back, on the page | task.commit · the task | user | — | the commit is one of the task's line |
| W41 | a line ended, on the page | line.drop · the line | user | — | team working; the line open; with a reason |
| W42 | Make, change, pause, resume, run now or delete one of the project's schedules (page alone) | schedule.write · the project | user | — | project open; to an existing one: it is `active` or `paused`. The instruction in the rules' one normal form, not blank, at most 8 KiB; the rule in one of its two shapes, its zone known and its next time computable ([data.md](data.md) 6.1). A new rule and a resume count from now; a new text alone keeps the next time; a paused schedule has none. Run now, of an `active` one alone, names the last run the page showed, or none: refused when there is a newer one (`projects.schedule_ran`) or when that one has not ended (`projects.schedule_running`); then the schedule is due now, unless it was due before. So two presses on the same last run start one. A change, a pause and a deletion ask back a run that has not ended. What is so already changes nothing |
| W43 | `schedule propose`: a schedule the manager suggests, and why | schedule.propose · the project | manager | its project | project open; W42's checks of the instruction and the rule, but at most 2 KiB (`projects.schedule_too_long` names the most). `--replaces` names a suggestion of this project that waits, else `projects.schedule_not_waiting`; that one no longer stands, in the same write. Then no more than five wait, this one counted, else `projects.schedules_waiting`. Nothing is in force by it. Kept while the machine is cut off as any command: a late one takes no suggestion away but the one it names, and that only while it waits |
| W44 | Accept or decline a suggested schedule (page alone) | schedule.answer · the suggestion | user | — | project open; the suggestion waits, else `projects.schedule_answered` or `projects.schedule_outdated`. Accepted, it is `active` and its time counts from now, as W42's. The answer names the suggestion and no text or rule: a suggestion's never change, so what comes in force is what the user was shown. The manager alone is told, a closed one too ([chat.md](chat.md) section 7) |

## 4. Local entries of the user, on any machine

These do not require a page service. They act on this machine only.

| # | Operation | Action · canonical target | Allowed | State required |
|---|---|---|---|---|
| L6 | `workriver brief` | R18 | as there | — |

## 5. Writes on a team's machine (that machine's stream)

All require: the caller's agent row is on this machine. "Team working" means
`team.state = working`, checked in the same transaction: **every operation that adds work,
agents or turns is fenced by it.**

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| T1 | `team finish` | team.finish · the team | teamlead | its intent | working; README section 5.2's conditions |
| T2 | `line add`, `line edit` | line.write · the line, and the repository it names | teamlead | its intent; the repository is of that intent's project | team working; the repository `active`; **a local-path repository: only when this machine is its machine**. The repository of a line is not changed after it is made. **The branch, when written: not its base; `feat/`, `fix/`, `chore/` or `spike/` and a name** (README section 5.3; the refusal says how to name it) |
| T3 | `line close`, `line drop` | line.end, line.drop · the line | teamlead | its intent | team working; the line open; close: a handoff text; drop: a reason |
| T4 | `line reopen` | line.reopen · the line | teamlead | its intent | team working; the line closed; a repository that is a local path, on the team's machine |
| T5 | `task add`, `task edit` | task.write · the task | teamlead | its intent | team working. `task.blind` is set at `task add` and cannot be edited. `--input` and `--revises` name outputs, `--reviews` a task or an output: each of its intent, looked up by its id alone; at most 100 different ones to work from and to change; to change: one version of a document, never an answer or what the task reviews, and nothing for a gate. Edited while it is `todo`. A blind review is made with no agent: its worker is T6a's |
| T5a | `task add --kind gate --blocks TASK` | task.block · the task it is put before | teamlead; worker | teamlead: its intent. worker: its task | team working; that task `todo` or `doing`, of the same intent and no gate; no option, order, line, input, review or cause. A blind worker is refused: it tells its teamlead. The other of the two is told ([task-panel.md](task-panel.md) 2.15) |
| T6 | `task assign TASK AGENT` | task.assign · the task and the agent | teamlead | both in its intent | team working; the agent not closed; the task `todo` or `doing`; **neither is blind: a blind review is refused here (T6a makes its worker), and so is an agent that is a blind worker (it has its one task)** |
| T6a | `task assign TASK --new NAME --harness H [--model M] [--dir D]` | task.assign_new · the blind review, and the new agent in its intent | teamlead | its intent | team working; **the task is a blind review** (any other task is refused: its agent is started by T14 and given the task by T6), `todo` or `doing`; **the harness is installed on this machine** (else refused with the list of what is); the name free, as for T14. The task has no `agent_id`: once assigned, it keeps that worker even if the worker is closed. **One unit**: the agent's row, `role = worker`, `starting`, `blind_task_id` this task; the task's `agent_id`; the reply "assigned to you" in the task's thread. The spawn is X25's and X11 settles it, as for every claim. To change reviewers, the teamlead drops the task, makes a new blind review with its own thread and runs T6a on that review |
| T7 | `task drop` | task.drop · the task | teamlead | its intent | team working; not delivered |
| T7a | `task drop TASK --reason WHY` | task.drop · a gate put before a task (T5a) | worker | the gates it put itself | as T7. The teamlead is told |
| T8 | `task start` | task.start · the task | worker: its task. blind worker: its blind task. **teamlead: any task of its intent that is its own or unassigned, never a blind review** | as said | team working; the task `todo` |
| T9 | `task deliver` | task.deliver · the task | worker: its task. blind worker: its blind task. **teamlead: a task of its intent whose `agent_id` it is** | as said | team working (a closed teamlead does not change that: its workers deliver what they hold); `doing`; 1 to 100 texts, each a new document or the one next version of an output the task was given to change; a review: its findings and the commit, which one of an output never names |
| T10 | `evidence add`, `note add` | task.annotate · the task | worker: its task. blind worker: its blind task, also after it delivered. teamlead: any task of its intent | as said | not dropped |
| T11 | `finding decide` | finding.decide · the finding | teamlead | the finding's task is in its intent | `open` |
| T12 | `merge request` | merge.request · the line | teamlead | its intent | team working; the line closed; **the line names a repository**; **its branch is not `spike/…`** (a spike is never merged) |
| T13 | `merge withdraw` | merge.withdraw · the merge request | teamlead | its intent | `requested`; no result |
| T13a | `merge done --sha --how`, `merge failed --note` | merge.result · the merge request | teamlead | its intent | team working; the request `requested`, with no result yet. Writes `merge_result` and a message in the intent's channel to the manager, in one transaction. The teamlead may have a worker do the merge; the teamlead records it |
| T14 | `agent start` | agent.start_worker · the new agent in its intent | teamlead | its intent | team working; **the harness is installed on this machine** (else refused with the list of what is); the name free. It assigns no task: that is T6. It makes no blind worker and has no option for one: that is T6a |
| T15 | `agent stop --generation --turn` | agent.stop · the agent, generation, turn | teamlead | a worker of its intent | — |
| T16 | `agent close --generation` | agent.close · the agent, generation | teamlead | a worker of its intent, including a blind worker | that generation; accepted while `starting`, as W29. A blind worker lives past delivery until closed by the teamlead, the user (W29) or a stopping team (X2) |
| T17 | `agent resume` | agent.resume · the agent | teamlead | a worker of its intent | **team working**; the agent `stopped` (known dead, never `lost`); no close arrived for it |
| T18 | `chat post` | chat.post · the place; the one recipient | teamlead; worker | its intent's channel and its threads | the recipient is the user, the manager, the teamlead or an agent of that intent. With no place given: as W23 |
| T19 | `chat post` | chat.post · the place; the one recipient | blind worker | **its thread only**, before its delivery and after | the recipient is the teamlead, or none |
| T20 | attach a file to a post | attachment.add · the message being posted | teamlead; worker; blind worker | as T18, T19 | in the post's transaction |
| T21 | `commit link`, `commit unlink` | task.commit · the task | worker: its task. teamlead: any task of its intent | as said | the commit is one of the task's line, or a full id that has not arrived |

## 6. Reads

A read resolves its target in one read snapshot and returns only the columns named.

| # | Read | Target · what is returned | Allowed | Scope |
|---|---|---|---|---|
| R1 | The sidebar | Open projects; intents under way (drafts too) with state, machine, size, needs-you and unread counts | user | — |
| R2 | A project | Title, state, model settings | user; manager | its project |
| R2a | A project's repositories | Each one's name, source kind, source, its machine for a local path, state | user; manager; teamlead; worker | its project / the project of its intent (blind worker: refused) |
| R2b | A project's rules | Of each of the three texts the version in force, its text and since when; the open suggestion with its text, its agent and its message. Of a message that shows a suggestion or a version, open or past: which text it is of | user | — |
| R3 | Machines, harnesses and quota | Name, state, version, `machine_harness` rows | user; manager; teamlead; worker | — (blind worker: refused) |
| R4 | An intent | The `intent` row. A teamlead also: the row of the intent it supersedes or was split from | user; manager; teamlead; worker | its project / its intent |
| R5 | A team | The `team` row written by the intent's machine | user; manager; teamlead; worker | its project / its intent |
| R6 | Lines of an intent; one line | The `line` rows; the handoff message's id | user; manager; teamlead; worker | its project / its intent |
| R7 | Tasks of an intent; one task | Text, state, agent, models, the delivery note's text, evidence, findings, dependencies, thread root | user; manager; teamlead; worker | its project / its intent |
| R8 | Its blind task | That task's text, state and thread root; the findings and evidence it wrote itself. **Tasks it depends on, the task it reviews, the finding that caused it, the outputs it was given, and anything a card refers to: the id only** (the id is returned, never left out). A list returns that one task | blind worker | its blind task |
| R9 | A merge request and its result | `merge_request`, `merge_result`, each with its repository, and what the request shows | user; manager; teamlead; worker | its project / its intent |
| R10 | An approval's summary | The `approval` row and its answers' deliveries | user; manager; teamlead; worker; blind worker | manager: an agent of its project; teamlead: an agent of its intent; any agent: an approval it raised |
| R11 | An approval's full request | The request's text | user | — |
| R12 | An agent's state | The `agent` row | user; manager; teamlead; worker | its project / its intent |
| R13 | An agent's output | Pages of its output file | user; teamlead | teamlead: a worker of its intent |
| R14 | A channel or thread, one page; one message whole | [chat.md](chat.md) section 4, within the scope of its section 5 | user; manager; teamlead; worker; blind worker | chat.md section 5 |
| R15 | Unread counts, and which messages those are, in pages; each is then read by R14 | Per channel | user | — |
| R16 | An attachment: its row, its bytes | The row; the bytes | whoever may read **its message** (R14) | The hash alone is refused; the same bytes under another message need that message's right |
| R17 | A code diff | For a line or a commit of it, **in that line's repository** | user; teamlead; worker | its intent (blind worker: refused; **a manager: refused, it never touches code**) |
| R18 | `workriver brief` | The caller's own brief ([runtime.md](runtime.md) section 7). **It includes, and this row grants, exactly:** for a teamlead, the handoff message of the intent it supersedes or was split from (that one message, not that channel). A blind worker's: its task and its thread only | manager; teamlead; worker; blind worker | itself |
| R19 | Leftover processes | Per machine: process, start, the agent its marker names, kind | user; teamlead | teamlead: those whose marker names an agent of its intent |
| R20 | Machine load | Samples and alerts | user; manager | — |
| R21 | To-dos | The project's `open` `todo` rows in rank order, in pages; its `archived` rows, newest first, in pages, and their count (decision 135); one `todo` row in any state | user; manager | its project |
| R22 | The change stream | What changed, for the page | user | — (agents: refused) |
| R24 | What became of an input | The input row and its delivery (a gate answer, a sweep: its receipt), as the five words; for a waiting message its place in the line and how long it has waited; for an agent, that it is held at an unconfirmed message and how many wait behind it | user | — |
| R26 | The outputs of an intent, or of one of its tasks (`output list`) | Of each delivery and each accepted gate answer: its number and version (`d1 v1`), its title, its task, its id | user; manager; teamlead; worker | chat.md section 5 (**blind worker: refused**, the same whatever is there: the refusal names no output and does not say whether one exists) |
| R27 | One output whole (`output show`) | A delivery: its text. A gate's answer in its parts: the result, the words of the option picked (the teamlead's), the user's words; never the message that tells the teamlead what to do next. Its files: their rows; and the bytes of the Nth, for the machine of the agent that asks (`GET /api/outputs/{id}/files/{n}`, an agent's read alone), checked each time as the output is | user; manager; teamlead; worker; blind worker | chat.md section 5. **A blind worker: the outputs its task was given, once it has started it, before its delivery and after**: the words alone (of an answer its result and the picked option's words, not that option's id; Other as such) and its files, each named `attachment N` without its id, by the version and N alone, never the number, the title, the version, who wrote it or whether a newer one is there. Any other id, its own delivery's too, is answered as one that is not there |
| R28 | A project's schedules | Each `active` or `paused` one: its text, its rule, when it is next due, and its last run with what became of it; the suggestions that wait, each with who suggested it; one suggestion of that project by its id, whatever became of it; and when a daily rule's first run would be, were it put in force now | user | — |

An agent has no read of "its pending messages": it is prompted; it does not poll.

## 7. Sidecar notices, reactions

### 7.1 Sidecar notices (`/api/sidecar`)

Every notice is authorized as `sidecar(agent, generation)` and is **dropped, with a log
line, unless all hold**: it came on the connection that sent `hello` for that agent and
generation, **and that connection is the one bound now** (a later `hello` for the same
agent and generation takes the binding); that generation is the agent's present one; its
close has not been accounted for. Both tokens end when the close is accounted for. **What each
notice may then change, and what it must match first (its turn, the row's state), is the
table of [runtime.md](runtime.md) section 12.3**: a notice of
an earlier turn, or a repeated one, does not move the row. **A delivery's state is written only by the data service, only
from an `entry` ([delivery.md](delivery.md) R6) or, for a close of a start whose sidecar
is dead, the machine service's report (R8), and a sidecar's `entry` can change only a
delivery of its own agent that is not ended**: the row is looked up by the connection's
agent and the id the entry names ([data.md](data.md) `delivery`), so one that names
anything else finds no row and changes nothing. Each write is made by the reaction named,
in one transaction.

| # | Notice | Target | Written by |
|---|---|---|---|
| S1 | `hello` | Its agent | X18 binds the connection. Every running row takes the state and turn as S2 allows. A row `starting` stays so. Publish `give`: every delivery of this agent that is not ended |
| S2 | `state`, `unusable`, `usable`, `compacted` | Its agent | X11 for a starting harness's first up report or launch failure; otherwise X18 for `agent.state`, `turn`, `runs_model`, and for `unusable_reason` and `unusable_since`, set by `unusable` and emptied by `usable`; `machine_harness` quota; X9 for the message, for `unusable` with the reason `quota` |
| S3 | `pending` added | A request of its agent | X19: opens an `approval` row. A request of a turn that was running when the team ended is opened too. X9 for the message to the user |
| S4 | `pending` settled | A request of its agent | X19: `approval.settled`; X7 for the answer it is evidence for |
| S5 | `entry` | A delivery of its agent | X7: a delivery that is not ended takes what is stated; an ended one does not change |
| S6 | `turn_ended` | A turn of its agent | X18: `agent.turn`; nothing of another agent and nothing of a delivery |
| S7 | `closed` | Its agent | X18: `agent.closed`, `close_outcome`, once per start (an earlier start's outcome in the row does not count); **its tokens end**; X16. Nothing of a delivery: the close's own `entry`, stated before `closed`, ends it |
| S8 | `notice`, `head` | Its agent | X9: a message for a classifier's refusal; the page is told the output grew |

### 7.3 Reactions

Each runs as `workriver`, reads the present state, and is safe to run again
([code.md](code.md) section 2). "Gate" means project state is current
([inputs.md](inputs.md) section 1.6).

| # | Reaction | Target | State required | May write |
|---|---|---|---|---|
| X1 | Start a team | A delegated intent, on the machine it was delegated to | Also at the data service's start. No team, or `start_try` above `team.tried`; **if the teamlead was closed by the user, the request is the user's or opens the intent again** (W13; closed by the user: the close row of its present start, the user's first, [runtime.md](runtime.md) section 12.4). **Never a `finished` or `stopped` team. While the teamlead's row is `starting`: only `team.tried` is taken up, no new claim. While a close of the teamlead is owed, or its row is `lost`: nothing, and `team.tried` is left**. A request that may not start the team is taken up: `tried` reaches it and nothing is claimed | `team`; the teamlead's `agent` row as `starting`. The spawn is X25's |
| X2 | Stop a team | A live team whose intent is abandoned. **And a `stopped` team with an agent not `closed`** | The second also at the data service's start | The first: `team.stopped`, nothing else. The second: nothing of `work`; each such agent is closed through `agents`; a stopped teamlead moved and not yet claimed is closed there at once, as archiving closes such a manager: its last start is dead on the machine it left. Run again: only those still not closed |
| X3 | Close a finished team's teamlead | A `finished` team's teamlead | Idle, **none of its requests pending, and no delivery waiting or in progress for it** (a close would make what waits for it `moot`: [delivery.md](delivery.md) section 7) (the card of a denial under `auto` is pending for at most its 1 minute, [sidecar.md](sidecar.md) section 5.5) | The agent closed |
| X5 | Write what is sent to an agent | A message, an answer, a stop or a close, in the unit that writes it | **Nothing about any agent's state is read** | Its `delivery` row with its written number: `waiting`; or, for a recipient that may not read the message's place, `not_done`, `not_visible` ([delivery.md](delivery.md) section 4), and then, in the same unit, the one system message to its sender ([delivery.md](delivery.md) section 9). A close: its row is the record that it was asked. A gate answer and a sweep have a receipt instead (`gate_receipt`, `order_receipt`), a gate also its task and its message |
| X6 | Give to a sidecar | An agent whose sidecar is connected | After the unit that writes a delivery or sets its message's `void_at` ([chat.md](chat.md) section 2): `give` with that delivery. At each `hello`: `give` with every delivery of the agent that is not ended. Nothing is kept of what was sent. By the dispatch, a step of the data service's one consumer; sent to that agent's connection and to no other ([runtime.md](runtime.md) section 12.1). A sweep is the machine service's own | Nothing; sends to the sidecar and does not wait |
| X7 | Write what is stated | A delivery that is not ended: on an `entry` of its agent's sidecar; for a close of a start whose sidecar is known dead, on the machine service's report (O2a) | — | That delivery, by [delivery.md](delivery.md) R6; for a close, the agent's row; **for a delivery that ended `not_done` or `unknown`, one system message to its sender in the same unit** ([delivery.md](delivery.md) section 9); **for a stop or a close that ended `effect`, the message it leaves in the agent's place** ([inputs.md](inputs.md) section 2.4), in that unit too |
| X9 | Post a message for a record | The record just written | In that record's transaction and stream, by the reaction or command that writes the record | `message` |
| X10 | Recover an agent | A manager or teamlead whose process died: its row is `stopped`, never `lost`. **A worker ended by its machine service's restart is not this row's**: its new start is claimed in the unit that records the deaths (M1), for each such worker this row's conditions allow ([services.md](services.md) 5.3) | The team working (a manager: its project open); **no close of it was written**. Leave a teamlead whose last start failed (`team.fail_reason` set) to `intent start-again`. A manager whose launch failed waits for `project start-again` | The agent's row, a new start |
| X11 | Complete or fail a launch | An agent row `starting` for a start | Still `starting` for that start. The first `hello` only binds and gets its `give`. A close in it is carried out before starting a harness. Otherwise the first report that the harness is up completes the launch no close reached with its session, model and version. A spawn failure, `state stopped` or the present child's exit before that report fails the launch. On success the agent takes the reported running state and turn. For a teamlead, change the team to `working` only if it is still `starting`. On failure the agent is `stopped`, and for a teamlead, **when the team is `starting`**, `team.failed` with the reason; **a `working` team stays `working`, with the reason in `team.fail_reason`** (shown as Stuck). **A `hello` for a start with a close not ended is bound and given it; one for a start the row has left is refused** | The agent's row; the team's row |
| X12 | Start and stop managers | Each open project's manager, on the machine its row names ([services.md](services.md) U23) | A project's manager is started when **no start of it was ever claimed, or `project.start_try` is above its row's `launch_try`, or its last close was not the user's** (`launch_try` is the request last taken up: at a claim, and when the user's close is written; a close of workriver's or of an agent holds nothing, [runtime.md](runtime.md) section 12.4). One whose launch failed waits for a request newer than that launch (W6). One whose process died is X10's. A closed manager gets its new start only once its close is accounted for ([runtime.md](runtime.md) section 12.4). Closed when the project is archived (a close of workriver's) | The manager's `agent` row |
| X13 | Detect harnesses | This machine | At the daemon's start | `machine_harness` |
| X14 | Send an idle reminder | An idle agent, per [runtime.md](runtime.md) section 6 | Not already sent for this idle period; still idle since then, no close arrived, its team not `stopped`, not waiting on the user: all in the writing unit | `reminder`; a message |
| X16 | Mark requests gone | The approvals of an agent that closed or changed generation | — | `approval.settled`, `gone` |
| X17 | Make a gate wait | A gate `todo` whose predecessors are all delivered; a gate with a dropped predecessor | The intent delegated to this machine and its team `working`, checked in the transaction that writes | `task.state = waiting` and its message to the user; for a dropped predecessor nothing is written: the read shows "its predecessor was dropped" |
| X18 | Record a sidecar's notice | Its agent (S1, S2, S6, S7) | The conditions of 7.1 and the notice's row of [runtime.md](runtime.md) section 12.3, checked in the writing unit. **By the daemon's one consumer, each connection's notices in the order they arrived; nothing else writes what a sidecar says is so** | `agent`; `machine_harness` quota; the tokens' end |
| X19 | Open or settle an approval | A request of an agent on this machine (S3, S4) | The conditions of 7.1 | `approval` |
| X22 | Record a behaviour test | This machine's harness | — | `machine_harness`: `passed_version`, `check_result`, `check_summary`, `checked_at` |
| X23 | Carry out a teamlead's stop or close | The agent, start (and turn) of T15, T16 | The same exact-target checks as X5. **The delivery row is written in the command's own unit (`origin` `local`, order number 200 or 100, its written number), a close's row being all that says it was asked, and the command answers from it at once: in its own unit, without waiting for any delivery** ([runtime.md](runtime.md) section 12.6). While its machine is cut off the command is kept like any other ([services.md](services.md) section 7); X6 gives it | A `delivery` of kind `stop` or `close` (a close's row is the record that it was asked) |
| X25 | Order a claimed launch | An agent row `starting` for a start | Its team, if any, is not `stopped` (X2 closes its agents), and no close of that start was written (its close row), **checked with the row in the unit that issues the start's tokens, the last before the order**. O1 is owed from that unit, and the machine starts at most one sidecar per agent and start number. A close or a team stop committed after that unit reaches the sidecar with its first `give`, and it starts no harness | The tokens; O1. X11 settles it |
| X27 | Send a scheduled run | A schedule | It is `active`, its project open, its `next_at` has passed, and it has no last run or one that ended in any way | One run: a system message to the project's manager, its delivery, and the schedule's last run and next time, in one unit ([runtime.md](runtime.md) section 6.1). If its next time cannot be computed: no run, and the schedule `paused` |

## 8. Test cases beyond one per row
