# next, revision 3.1: the permission inventory

**Status: FIXED NOW.** The main document is [README.md](README.md). This file closes round
3's P1-6. It replaces the table of revision 3's README section 6.

Every way in is one row: every command and route, every read, every sidecar notice, every
peer call, every reaction. **Every row is a test case**: the allowed principals succeed, in
the state named; every other principal is refused; the allowed principal is refused outside
its scope and outside the state.

## 1. The rules **[one-way]**

1. **Default deny, for everyone.** What is not a row here is refused: for agents, for the
   user, for sidecars, peers and workriver itself.
2. **Authenticate at the entry**: the token gives a principal
   ([runtime.md](runtime.md) section 4.1). Nothing later asks who the caller is.
3. **Resolve, then authorize, inside the operation's transaction** (a read: inside its read
   snapshot). The operation first resolves the **canonical target** from the id it was given
   (the row itself, and the rows that say whose it is), then asks
   `authorize(principal, action, target)`, then checks the state, then writes. No other
   write can come between.
4. **An id carries no right.** A task's id, an attachment's hash, a message's id, a parent's
   id, a route's alias decide nothing. Only the resolved target and the principal's binding
   do.
5. **Containing gives no right.** Containment is used only for the scope column: "the
   target's intent is the principal's intent".
6. **Authorization is not validation.** "May it" is this file; "is the request well formed
   and the state right" is the state column and each domain's rules. A refusal says which.
7. **A credential serves one purpose.** A sidecar's token is good for `/api/sidecar`, for its
   agent and its generation. A peer's is good for `/api/peer`. Neither can call a route of
   section 3 or 4.
8. **Reactions run as "workriver itself"** and may do only what section 7 lists, on the
   target named there.

## 2. Principals and their bindings

| Principal | Bound to (read from the database at the call) | Scope word used below |
|---|---|---|
| `user` | The user's token or the page's session. **Writes only on the page machine while its service runs** | — |
| `manager` | An `agent` row with `role = manager`, not closed, its generation the token's; its `project_id` | "its project" |
| `teamlead` | An `agent` row with `role = teamlead`, not closed, its generation the token's; its `intent_id`; the team is on this machine | "its intent" |
| `worker` | An `agent` row with `role = worker`, not closed, its generation the token's; its `intent_id` | "its intent"; "its task": a task whose `agent_id` it is |
| `blind worker` | A worker that holds an undelivered blind review (at most one). **Replaces `worker` for every row** | "its blind task", "its thread": that task's `thread_root` and the replies under it |
| `sidecar` | The agent id and generation of its token | "its agent" |
| `peer` | The machine on the other end of the connection, as `hello` said and the records confirm | "the page machine" / "machine B" |
| `workriver` | Reactions, on this machine | — |

"Page machine, serving" as a state means: this machine's page service runs and its own
number is the highest it has seen.

## 3. Writes on the page machine (project stream)

All require the state "page machine, serving". Agents here are managers.

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| W1 | `project add` | project.make · the new project | user | — | — |
| W2 | `project edit` | project.edit · the project | user | — | not archived |
| W3 | `project archive` | project.archive · the project | user | — | open |
| W4 | `project start-again` | project.start_manager · the project | user | — | its manager is closed or stopped |
| W5 | `machine add`, `machine remove` | machine.register · the machine | user | — | — |
| W6 | `site add`, `site remove` | site.register · the site (its project, its machine) | user; manager | manager: the site's project is its project | the machine is registered |
| W7 | `site edit --approvals` | site.approvals · the site | user | — | registered |
| W8 | `intent add` | intent.make · the new intent in a project | user; manager | its project | project open |
| W9 | `intent edit` (title, goal, brief) | intent.edit · the intent | user; manager | its project | draft or delegated |
| W10 | `intent edit --lead-harness/--lead-model` | intent.lead_model · the intent | user; manager | its project | draft |
| W11 | `intent rank` | intent.rank · the intent | user; manager | its project | draft or delegated |
| W12 | `intent delegate --site` | intent.delegate · the intent and the site | user; manager | both in its project | draft; the site registered; the site check did not say "missing" or "not a checkout" |
| W13 | `intent start-again` | intent.start_team · the intent | user; manager | its project | user: the team is `failed`, or its teamlead is closed or stopped. **manager: the same, except when the teamlead's `closed_by` is `human`** |
| W14 | `intent abandon` | intent.abandon · the intent | user; manager | its project | draft or delegated |
| W15 | `intent supersede` | intent.supersede · the old intent and the new one | user; manager | its project | the old one draft or delegated; one transaction |
| W16 | `intent split` | intent.make with `split_from` · the new intent, the source | user; manager | its project | the source delegated |
| W17 | `intent done` | intent.done · the intent and its team as synced | user; manager | its project | delegated; README section 5.1's conditions |
| W18 | `todo add`, `todo done` | todo.write · the to-do | user; manager | its project | — |
| W19 | `merge queue`, `merge done`, `merge return` | merge.handle · the merge request as synced | user; manager | the request's intent is in its project | the request `requested` and not withdrawn here; `done`: the commit given is the request's, or the result of merging it |
| W20 | `chat post` (the user, from the page) | chat.post · the place; the one recipient | user | — | the place exists; an intent channel only when delegated; the recipient is in that channel |
| W21 | `chat post` (a manager) | chat.post · the place; the one recipient | manager | the project channel of its project, or an intent channel of its project | as W20 |
| W22 | mark read | chat.mark_read · the place | user | — | the page machine number given is the present one |
| W23 | void | input.void · the input (a message, a gate answer, an approval answer, an order) | user | — | written by the user; no receipt here |
| W24 | answer a gate | gate.answer · the gate task as synced | user | — | the gate shows `waiting` here |
| W25 | answer an approval | approval.answer · the approval as synced | user | — | it shows `pending` here |
| W26 | stop a turn | agent.order_stop · the agent, generation, turn | user | — | the agent row is here |
| W27 | close an agent | agent.order_close · the agent, generation | user | — | the agent row is here |
| W28 | end leftover processes | process.order_sweep · the machine and the named processes | user | — | the list is not empty |
| W29 | resend | chat.resend · the delivery | user | — | the delivery is final and eligible ([inputs.md](inputs.md) 1.4) |
| W30 | attach a file to a post | attachment.add · the message being posted | user; manager | as W20, W21 | in the post's transaction |

## 4. Writes on a team's machine (that machine's stream)

All require: the caller's agent row is on this machine. "Team working" means
`team.state = working`, checked in the same transaction: **every operation that adds work or
agents is fenced by it.**

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| T1 | `team finish` | team.finish · the team | teamlead | its intent | working; README section 5.2's conditions |
| T2 | `line add`, `line edit` | line.write · the line | teamlead | its intent | team working |
| T3 | `line close`, `line drop` | line.end · the line | teamlead | its intent | team working; the line open; close: a handoff text |
| T4 | `line reopen` | line.reopen · the line | teamlead | its intent | team working; the line closed |
| T5 | `task add`, `task edit` | task.write · the task | teamlead | its intent | team working |
| T6 | `task assign` | task.assign · the task and the agent | teamlead | both in its intent | team working; the agent not closed; **a blind review: the agent holds no other undelivered blind review** |
| T7 | `task drop` | task.drop · the task | teamlead | its intent | not delivered |
| T8 | `task start` | task.start · the task | teamlead; worker; blind worker | its task | team working; the task `todo`; the blind limit as T6 |
| T9 | `task deliver` | task.deliver · the task | teamlead; worker; blind worker | its task | `doing`; a note; a review: its findings and the commit |
| T10 | `evidence add`, `note add` | task.annotate · the task | teamlead; worker; blind worker | its task (teamlead: any task of its intent) | not dropped |
| T11 | `finding decide` | finding.decide · the finding | teamlead | the finding's task is in its intent | `open` |
| T12 | `merge request` | merge.request · the line | teamlead | its intent | team working; the line closed |
| T13 | `merge withdraw` | merge.withdraw · the merge request | teamlead | its intent | `requested` |
| T14 | `agent start` | agent.start_worker · the new agent in its intent | teamlead | its intent | team working; **the harness is installed on this machine** (else refused with the list of what is); the name free |
| T15 | `agent stop --turn` | agent.stop · the agent, generation, turn | teamlead | a worker of its intent | — |
| T16 | `agent close` | agent.close · the agent, generation | teamlead | a worker of its intent | that generation |
| T17 | `agent resume` | agent.resume · the agent | teamlead | a worker of its intent | `stopped`; **not closed by the user** |
| T18 | `chat post` | chat.post · the place; the one recipient | teamlead; worker | its intent's channel and its threads | the recipient is the user, the manager, the teamlead or an agent of that intent |
| T19 | `chat post` | chat.post · the place; the one recipient | blind worker | **its thread only** | the recipient is the teamlead, or none |
| T20 | attach a file to a post | attachment.add · the message being posted | teamlead; worker; blind worker | as T18, T19 | in the post's transaction |

## 5. Reads

A read resolves its target in one read snapshot and returns only the columns named.
"Its intent's" for a teamlead includes the intent it supersedes or was split from, for R4
only.

| # | Read | Target · what is returned | Allowed | Scope |
|---|---|---|---|---|
| R1 | The sidebar | Open projects; intents under way with state, machine, needs-you and unread counts | user | — |
| R2 | A project | Title, state, model settings | user; manager | its project |
| R3 | Machines, sites, harnesses and quota | Name, state, version, sites and approval modes, `machine_harness` rows | user; manager; teamlead; worker | — (blind worker: refused) |
| R4 | An intent | The `intent` row | user; manager; teamlead; worker | its project / its intent |
| R5 | A team | The `team` row of the intent's site's machine | user; manager; teamlead; worker | its project / its intent |
| R6 | Lines of an intent; one line | The `line` rows; the handoff message's id | user; manager; teamlead; worker | its project / its intent |
| R7 | Tasks of an intent; one task | Text, state, agent, models, delivery note, evidence, findings, dependencies, thread root | user; manager; teamlead; worker | its project / its intent |
| R8 | One task | The same, **for its blind task only**; a list returns that one task | blind worker | its blind task |
| R9 | A merge request and its handling | `merge_request`, `merge`, and what the request shows (reviews of that line for that commit, unhandled findings, models) | user; manager; teamlead; worker | its project / its intent |
| R10 | An approval's summary | The `approval` row and its answers' receipts | user; manager; teamlead; the agent that raised it | manager: an agent of its project; teamlead: an agent of its intent |
| R11 | An approval's full request | The request's text, fetched from the agent's machine | user | — |
| R12 | An agent's state | The `agent` row | user; manager; teamlead; worker | its project / its intent |
| R13 | An agent's output | Pages of its output file | user; teamlead | teamlead: a worker of its intent |
| R14 | A channel or thread, one page; one message whole | [chat.md](chat.md) section 4, within the scope of its section 5 | user; manager; teamlead; worker; blind worker | chat.md section 5 |
| R15 | Unread counts | Per channel | user | — |
| R16 | An attachment: its row, its bytes | The row; the bytes fetched from `held_by` | whoever may read **its message** (R14) | The hash alone is refused; the same bytes under another message need that message's right |
| R17 | A code diff | Computed on the site's machine for a line or a commit of it | user; manager; teamlead; worker | its project / its intent (blind worker: refused) |
| R18 | `workriver brief` | The caller's own brief ([runtime.md](runtime.md) section 7) | manager; teamlead; worker; blind worker | itself. A blind worker's: its task and its thread only |
| R19 | Leftover processes | Per machine: process, start, the agent its marker names, kind | user; teamlead | teamlead: those whose marker names an agent of its intent |
| R20 | Machine load | Samples and alerts | user; manager | — |
| R21 | To-dos | The project's `todo` rows | user; manager | its project |
| R22 | The change stream | What changed, for the page | user | — (agents: refused) |
| R23 | `workriver guide` | The embedded guides | any authenticated principal | — |
| R24 | A receipt, with its input | The input row and its receipt, as the five states | user | — |
| R25 | Its own pending messages | — | nobody: an agent is prompted; it does not poll | — |

## 6. Sidecar notices and peer calls

**Sidecar** (`/api/sidecar`). Every notice is authorized as `sidecar(agent, generation)`;
**one for a generation that is not the agent's present one is dropped**, with a log line.
The rows are written by the daemon as `workriver`, each in its own transaction.

| # | Notice | Target | Effect |
|---|---|---|---|
| S1 | `hello` | Its agent | The connection is bound to that agent and generation; reconcile |
| S2 | `state`, `quota`, `compacted` | Its agent | `agent.state`, `quota_until`; `machine_harness` quota; a system message (X9) |
| S3 | `pending` added | A request of its agent | An `approval` row, by `inputs`; a system message to the user |
| S4 | `pending` settled | A request of its agent | `approval.settled`; evidence for the answer in flight |
| S5 | `echo`, an action's outcome | An action of its agent | Evidence for the receipt of that action id, on the side that receipt lives |
| S6 | `turn_ended` | A turn of its agent | The delivery it names is settled, in the stream that delivery is in; evidence for a stop |
| S7 | `closed` | Its agent | `agent.closed`, `close_outcome`; tokens end |
| S8 | `notice`, `head` | Its agent | A system message for a classifier's refusal; the page is told the output grew |

**Peer** (`/api/peer`, and the fetch channels). Authorized as `peer(machine)`.

| # | Call | Allowed | State required | Effect |
|---|---|---|---|---|
| P1 | `hello` | any paired machine | — | Versions, the page machine number, progress |
| P2 | `pull` of the answering machine's own stream | the page machine | its number is the highest the answerer has seen; versions equal | Increments or the whole content |
| P3 | `push` of P and of other machines' streams | the page machine | the same | Applied by [data.md](data.md) section 5 |
| P4 | `changed` | machine B, to the page machine | — | The page machine pulls |
| P5 | `pull` of P | a machine about to take the role | the answerer is the page machine on record and **its page service is stopped** | The rest of P |
| P6 | fetch an attachment's bytes | the page machine, for a reader allowed by R16; a team's machine, for one of its agents allowed by R16 | the answerer is `held_by` | The bytes |
| P7 | fetch an agent's output; an approval's full request | the page machine, for a reader allowed by R13 / R11 | the agent is on the answerer | Pages; the text |
| P8 | check a site; detect harnesses again | the page machine, for the user or a manager (W12; the machine page) | — | Whether the directory exists and is a git checkout; `machine_harness` rewritten by the answerer |
| P9 | run git for a diff | the page machine, for a reader allowed by R17 | the site is on the answerer | The diff |
| P10 | fetch machine load | the page machine, for R20 | — | Samples |

The page machine authorizes the reader (section 5) before it asks; the answering machine
authorizes the peer and the object's place.

## 7. Reactions

Each runs as `workriver`, reads the present state, and is safe to run again
([code.md](code.md) section 2). "Gate" means project state is current
([inputs.md](inputs.md) section 1.6).

| # | Reaction | Target | State required | May write |
|---|---|---|---|---|
| X1 | Start a team | An intent delegated to a site of this machine | Gate. No team, or `start_try` above `team.tried`; **if the teamlead was closed by the user, `start_by` is `human`** | `team`; the teamlead's `agent` row as `starting` |
| X2 | Stop a team | A team whose intent is abandoned, or not in P | Gate | `team.stopped`; closes its agents |
| X3 | Close a finished team's teamlead | A `finished` team's teamlead, idle | — | The agent closed |
| X4 | Order arrived messages | A message of another stream in a channel this machine orders | — | `chat_order` in this machine's ordering stream |
| X5 | Accept an input | An input that names this side and has no receipt | Gate; settled; next in `ord` | The receipt (`gate_receipt`, `approval_receipt`, `order_receipt` in M; `chat_delivery` in P for a manager, in M otherwise); for a gate, the task and its message |
| X6 | Dispatch an accepted action | A receipt `accepted` on this side | The exact target still matches (agent, generation, turn, request, processes) | Nothing; calls the sidecar |
| X7 | Record or reconcile | A receipt `accepted` or `unconfirmed` without a reason, on this side | — | That receipt; for an approval, its settlement; for a close, the agent's row |
| X8 | Hand a message to an idle agent | The next waiting message for an agent on this side | The agent idle; no earlier delivery to it accepted and unissued; its scope allows the place now | As X5–X7 for a delivery |
| X9 | Post a system message | The record just written | In that record's transaction | `message` (and its order row when the streams agree) |
| X10 | Recover an agent | A manager or teamlead whose process died | The team working (a manager: its project open, page machine serving); **not closed** | The agent's row, a new generation |
| X11 | Complete a launch | An agent row `starting` for a generation | Still `starting` for that generation | The row `idle`; **else the spawned process is ended** |
| X12 | Start and stop managers | Each open project | Page machine, serving / the service stopping | The manager's `agent` row |
| X13 | Detect harnesses | This machine | At the daemon's start; on P8; when a start failed for a missing harness | `machine_harness` |
| X14 | Send an idle reminder | An idle agent, per [runtime.md](runtime.md) section 6 | Not already sent for this idle period | `reminder`; a message |
| X15 | Apply a packet or a whole content | A stream | [data.md](data.md) section 5; the sender allowed by P2, P3, P5 | That stream's rows, its packets, its progress |
| X16 | Mark requests gone | The approvals of an agent that closed or changed generation | — | `approval.settled`, `gone` |

## 8. Test cases beyond one per row

- **Substitution**: a worker reads R7 with a task id of another intent; R16 with a hash it
  knows from another message; R9 with a merge request of another intent; W23 for an input
  another user action wrote on a different target; T15 with a worker of another intent.
- **Wrong side**: a receipt for an input written by a machine the input does not name is
  never read (X5's key includes `owner`); a `chat_delivery` in M for a manager's recipient
  is never read.
- **Old generation**: a token of generation G after G+1 began; a sidecar notice of G; T16
  naming G.
- **No fallback**: with an agent's token set and refused, the command line does not use the
  user's.
- **Blind**: every row of sections 4 and 5 as a blind worker; an agent given a blind review
  while holding ordinary tasks; the same agent after delivering.
- **The user is not everything**: the user calling T1–T19; the user writing on a machine
  that is not serving; the user reading R18.
- **Services**: `workriver` writing a receipt for an input that names another side; a
  reaction starting a team with the gate closed; a peer calling a route of sections 3–5.
