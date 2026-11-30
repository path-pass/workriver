# next: changes in revision 3

The main document is [README.md](README.md), "R" below. For each of the user's decisions 25
to 41 and each of round 2's 24 findings: what was done and where. For a finding on a part
that is direction only, the segment that will settle it is named.

## 1. What changed in kind

| | Revision 2 | Revision 3 |
|---|---|---|
| Language | Chinese | English, with a glossary (R §2) |
| Scope | Everything detailed at once | N1's part fixed; N2–N6 direction; one-way doors listed (R §3) |
| Packets | Kept for ever; a new machine replays from 1; schema append-only | Kept only to be sent; a stream can be sent whole; schema free (data.md §5) |
| Input status | One outcome per input, plus "unknown" | Progress and result, two columns; a full case table (inputs.md) |
| Stream of a row | By who wrote it ("all the manager writes is P", "all an agent says is M") | By what the record is (data.md §2) |
| Chat's writes | Chat opened its own transactions | Chat joins the caller's transaction (chat.md §4) |
| Recipients | Parsed mentions | Stored effective recipients; `owner` resolved at hand-over (chat.md §2) |
| Output log | A JSONL file | A SQLite file per agent (runtime.md §3) |
| Reminders | Retired as workflow | Idle reminders kept; the merge reminder dropped (runtime.md §6) |
| Files | 8 | 9: `sync.md` split from `data.md` so the fixed part stands alone |

## 2. The user's decisions 25–41

| # | Decision (short) | Done | Where |
|---|---|---|---|
| 25 | The user may stop any turn and close any agent from the page; close asks once, stop does not; both leave a system message; a stop names the turn; leftovers are the user's only | `agent_order` with `stop` (turn required), `close`, `sweep`; the system message on confirmation; re-arranging is the teamlead's. A closed manager or teamlead stays closed until "start again" | inputs.md §2.4; R §6, §8; R §11.6 |
| 26 | Models: the manager's is a project setting; an intent carries the teamlead's and the workers' range; defaults from the project; `agent start` refuses outside the range; the product shows what really runs and does not judge | Columns on `project` and `intent`; the refusal at the command; `agent.runs_model`, `runs_version` | data.md §6.1, §6.2; runtime.md §9; R §9.1 item 10 |
| 27 | The output log is one SQLite file per agent, written by the sidecar, not synced, not captured; indexed; bounded paging; no retention; size shown, warning near 10 GB; the harnesses' own files are not ours | As decided | runtime.md §3; R §8 |
| 28 | Quota exhausted: record and show only | `agent.state = waiting_quota`, `quota_until`; the machine's quota state; a system message to the teamlead; nothing automatic | runtime.md §6; data.md §6.2 |
| 29 | Idle reminders stay (10 and 30 minutes); judge the merge reminder | Kept, three situations, the `reminder` table against repeats, a deadline not a poll. The merge reminder is workflow: dropped, with the reason | runtime.md §6; code.md §3; data.md §6.2 |
| 30 | Install and upgrade manual; versions on the machine page; a mismatch stops only sync; a daemon restart stops no agent; autostart is the user's; after a reboot the team is gone until the daemon starts | As decided | runtime.md §1, §10; sync.md §3, §6; R §10 |
| 31 | Cutover complete and direct; nothing for old data | Stated; nothing in any table or module for it | data.md §6.4; R §1; code.md §5 item 12 |
| 32 | English | Done; glossary | R §2 |
| 33 | An @ never interrupts a running turn; "not delivered: busy"; the same between agents | As decided | chat.md §3.2; inputs.md §4.2 |
| 34 | `react-virtuoso` approved, only it; measure a 10,000-message channel first | As decided | chat.md §9; R §9.2 N4 |
| 35 | Emergency activation voids the whole unsynced tail; what synced stays; outside facts are not undone; the confirmation shows the watermark | As decided; receipts whose input is gone are listed | sync.md §5.2, §5.3; inputs.md §4.11 |
| 36 | Only the teamlead decides findings; chores removed; no "mark as to-do" | As decided. The manager's own `todo` list stays; it is not a user's to-do | R §5.5, §11.9; data.md §6 |
| 37 | The behaviour test is triggered from the machine page, never blocks; the page shows the executable, its version, the last passing version, "not tested" or the failure | Columns on `machine_harness`; the page | data.md §6.2; runtime.md §8; R §8 |
| 38 | Progress and result are two columns; "cannot be confirmed" is reconciled by the system; every action has its id; one case left to the user, with Resend | As decided. One wrinkle: an approval answer whose agent died ends as "not accepted: the target is gone" | inputs.md §1.2–1.4; R §11.2 |
| 39 | A complete case table: four kinds × fourteen situations, each cell an acceptance case | Written out in full, no "see elsewhere" | inputs.md §4; R §9.1 item 16 |
| 40 | Reverses "keep every changeset": two ways to send in one format; packets deleted once everyone has them; a limit for offline machines; schema not restricted; the three-step upgrade; inputs processed because they have no result; of P1-2 only the shape check stays; no history page | As decided. Table shapes fixed now; the exchange is direction | data.md §5; sync.md §3, §4, §6; inputs.md §1.6 |
| 41 | Performance: partial refresh on the "someone else's message" tier; "many changes at once" is a condition, not a number; switching to a large intent stays 200/500 ms, its graph's first layout 1 s / 1.5 s with a placeholder | As decided | perf.md §2 |

## 3. Round 2's findings

All 24 are accepted, except where a decision replaces them (noted).

| # | Finding (short) | Done | Where |
|---|---|---|---|
| P1-1 | A session per transaction; non-null keys; no empty packets | Fixed now | data.md §4; R §9.1 items 1, 2 |
| P1-2 | Equal schema version does not stop an old packet skipping a table | Replaced by decision 40 except the shape check, which is fixed now: every change's table shape is checked before apply | data.md §5.2, §5.5 |
| P1-3 | The same machine is not the same stream; chat cannot join an outer transaction | Fixed now: the writer matrix by record; chat takes the caller's transaction; a cross-stream order row is an idempotent second transaction | data.md §2, §4; chat.md §3.1, §4 |
| P1-4 | Replay, reconnect and start-up reactions lack one gate | Fixed now: inputs are taken up only when project state is current and settled, in `ord`; `ord` is a stored counter, not a clock; reactions read present state and history triggers nothing | inputs.md §1.6; code.md §2; data.md §3 |
| P1-5 | The external effects have no common receipt boundary | Fixed now: accept, act, confirm, record; action ids on every effect; an approval stays pending until an answer is confirmed; `sweep` may name a closed or unknown agent; the reactions' permission to carry out the user's operations is in the table | inputs.md §1.3, §2.3, §2.4; R §6 |
| P1-6 | Delivery needs stable recipients and the real turn | Fixed now: `chat_recipient`; delivery bound to generation and turn; the turn's end names the action; per-recipient state and a summary | chat.md §2, §3.2; inputs.md §4.14 |
| P1-7 | The blind boundary misses the brief, subscriptions and fetches | Fixed now: one function for every read path; the blind brief has no dependency notes; agents hold no subscriptions; attachments and diffs by the object's permission | R §6; chat.md §5; runtime.md §7 |
| P1-8 | Handover and emergency rebuild lack crash-safe boundaries | Direction: settled in **N6**. Decided now what it rests on: the whole content replaces P in one transaction; receipts are kept and listed; no arbitration | sync.md §5; data.md §5.4 |
| P1-9 | Completion can skip the handoff or leave a working team | Fixed now: `team finish` with its five conditions and its own handoff message; `intent done` needs the finished team; nothing restarts a finished team | R §5.1, §5.2; chat.md §7 |
| P2-1 | Requesting a void and winning the race must show apart | Fixed now: a void is a request; the page shows "void requested" until the receipt; per recipient for a message | inputs.md §1.5, §4.6, §4.14 |
| P2-2 | Machine identity must bind the connection, the stream's source and the input's target | Fixed now: a receipt only from the machine the input names, an order row only from the ordering machine; `attachment.held_by`. The pairing and the session binding: **N5** | runtime.md §4.2; data.md §6.2; sync.md §1 |
| P2-3 | A stopped sync must tell retry, repair and loss apart | Direction: **N5**. The table of cases is given | sync.md §4 |
| P2-4 | An exact-commit merge needs a verifiable record and a meaning for withdrawal | Fixed now: `request_sha`, `merged_sha`, `how`; the withdrawal read before merging; unverifiable is not recorded; review evidence bound to the line; what counts as unhandled | R §5.6; data.md §6.1 |
| P2-5 | Module ownership would drift back to a centre | Fixed now for N1's modules: the store's registry; reads through the owner; `inputs` alone settles approvals; `work` split into `projects`, `work`, `merges`; `brief` its own module | code.md §4 |
| P2-6 | Recovery lacks a durable event position and clear end states | Direction: **N2**. Decided now: close wins over recovery; a project made while the page runs gets its manager | runtime.md §2, §7, §11 |
| P2-7 | Claude's N0 conditions and the leftover scan must be narrowed | Direction: **N3** (and N2 for the scan). The narrowed statements are in | runtime.md §5, §8 |
| P2-8 | No comparable identity for "this project's checkout" | Fixed now: only "exists and is a git checkout" is checked; a past quota time is "last seen" | runtime.md §9; R §11.11 |
| P2-9 | Segment acceptance and performance timing can pass without proving | Fixed now for N1 (stand-ins named; one database for the generator; four machines moved to N5). The measuring rules (trace id, commit time as the start, DOM assertion, frame windows, void batches, the sidebar's checks): **N4/N5** | R §9.1; perf.md §2, §5, §6 |
| P2-10 | Delivery latency and unread counts are loosely defined | "Delivered" means handed to the agent; unread means @ of the user, with its index; the large intent keeps 200/500 ms (decision 41); one connection under load is item 21, **N5** | perf.md §2, §3, §4; chat.md §3.3 |
| P3-1 | Drop the per-row history page | Dropped (also decision 40) | data.md §5.1; R §10.12 |
| P3-2 | No reply protocol for the stop; keep merge queue fields only if used | The manager is prompted once, no protocol; `merge.rank` removed | runtime.md §7; data.md §6.1; R §11.12 |
| P3-3 | Behaviour tests instead of source greps and a blanket 3× rule | Done: no grep test; the crate hides chat's tables; indexes and curves checked, the tiers are the gates; a segment re-runs what it changed | code.md §5 item 14; perf.md §3, §6 |
| P3-4 | Chat's five tables: one purpose each; no plug-in interface; bounded pending | Done: recipients written once; a concrete service; `next_for` returns one | chat.md §2, §4 |
| P3-5 | One wording of the status values; fewer time columns; a log that pages | Done: progress and result defined once (inputs.md §1.2) and referred to; `updated_at` only where shown; the output file is indexed | inputs.md §1.2; data.md §6; runtime.md §3 |

The review's sections 4 and 5 (its view of revision 2's 14 objections and 11 open
questions) agree with revision 2 except open question 2, which decision 41 settles; they are
carried out as above. Its section 6 (what must be fixed before N1's tables, its domain
logic, its command line and permissions) is the list of what is "fixed now" in R §3.
