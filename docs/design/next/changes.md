# next: changes

The main document is [README.md](README.md), "R" below. First revision 3.6 (delivery
designed again from the needs); then revision 3.5 (one mechanism for everything sent to
an agent); then revision 3.4 (several repositories); then revisions 3.3, 3.2 and 3.1; then
revision 3's ledger.

# Revision 3.6

One thing: decisions 170 to 186, the user's except 179 (the manager's answer, which the
user did not dispute) and 182 (the manager's reading, told to the user); on 2026-12-13 the user let both go on as they are for now («14条 先这么推进»). **[delivery.md](delivery.md) is written anew
from five needs and seven facts, and a mechanism is in it only where a need is named for
it.** Revision 3.5 gave delivery explicit states; its mechanism kept every waiting thing
in the database and had the sidecar ask for the next, and each race between the two
processes on "who has it now" had become a row of a table. The user asked for the design
from first principles, and sketched a queue that is the sidecar's own.

| What | Before | Now | Where |
|---|---|---|---|
| Where a waiting thing is | In the database only | In the database's row and in an entry of the agent's file, one file per agent for all its starts. One rule between them: the data service gives every delivery that is not ended, when it is written and at every `hello` | delivery.md R1, R2 |
| Who decides when and which first | The data service chose one that fitted what the sidecar's `take` said of its situation | The sidecar alone, by the two numbers each thing carries | delivery.md R4, §5 |
| The frames of delivery | `owed`, `more`, `ask` down; `take`, `outcome`, `used` up | `give` down, `entry` up | delivery.md §6 |
| The states of a row | Eight, changed only by one of 25 rows of a transition table; a table of 20 rows from a report to a state | Six. A row that is not ended takes what the sidecar states; an ended row never changes. No table | delivery.md R6, §4 |
| Never twice | `handed` committed before the thing was given; the action record's three states | "Begun" is durable in the file before the first byte; a begun entry whose harness is gone without its evidence ends `unknown` | delivery.md R3, R5 |
| What a dead start left | The data service ended what was handed to it `unknown` | Nothing is written at a death. The agent's next start reads the entries and states them; with no next start the row stays as it is beside the agent's state (decision 172) | delivery.md R7, §8 |
| A role as an addressee | A role's message was `unclaimed` until the role had a holder, and went back when the holder left | A role is one agent for its life, made with its project or intent; a new holder is a start that does not resume (decisions 170, 176) | delivery.md §4 |
| A close and the messages not begun | Ended "not delivered: the agent is closed" | They stay to do (decision 171) | delivery.md §8 |
| A take-back | Decided in its unit | The message is marked and given again; the entry's statement says which it was (decision 173) | delivery.md §7 |
| A machine cut off | Nothing takes effect | What its files hold goes on, and is stated when it is back (decision 174) | delivery.md §8 |
| The quota used up, a sign-in expired | A state `waiting_quota` with a reset time and a schedule of reads; an expired sign-in a fact of its own | One rule for every error that means the harness cannot be used now: the message whose turn failed so is to do again; once a minute, while a message is to do, the sidecar asks the harness by its own read or tries with that message (decision 177) | delivery.md §5, §10 |
| Whose the "cannot be used" fact is | An expired sign-in was cleared on every agent of a machine and harness when a turn of any of them ended normally | Each agent's is set and ended by its own sidecar alone (decision 182: the manager's reading, which the user let go on for now on 2026-12-13) | runtime.md §6 |
| Where a manager runs | A field of the project, copied to the manager at each claim of a start | A field of the manager's own row; a project is on no machine (decision 185) | data.md §2 |
| An ended entry | The action record kept everything | It keeps its id and its result and loses its content (decision 178) | delivery.md §4 |
| The reasons of "not done" | 12 codes over `no_effect` and `moot` | 6, under `not_done` | delivery.md §4 |
| When a message took effect | At the first of the harness's echo and the model's first output (the user's two), or, for a harness with no echo, the end of the call that wrote it | At the model's first output; a turn that ends with none: `not_done`, `no_output` (decision 180) | delivery.md §5 |

# Revision 3.5

One thing: the user's decisions 102 to 125. **Everything sent to an agent (a message, an
answer, a stop, a close) goes through one mechanism with one set of states**, written in
[delivery.md](delivery.md), a new file.

**Why a layer was removed.** One sentence stood in the design as the user's: a message
never interrupts a running turn. (It came from the manager's proposal of 2026-11-30, which
the user agreed to that day («可以») and reversed on 2026-12-02: decision 116 supersedes it.
An earlier wording here said "it was not his": wrong.) Around it, review rounds had built a layer nobody had asked for: the daemon
accepted a message only for an agent it saw idle, walked the waiting inputs to find the
next one, ordered them "P first", and kept a delivery's progress and result in two columns
with their own codes; the sidecar kept a queue of its own. The user asked why the daemon
looks at an agent's idleness at all, said that the real fault was that delivery had no
explicit state management, and had one message's life traced from first principles. The
layer below is removed because it came from review rounds, not from the user, and because
the state machine makes each part of it unnecessary. Nothing of it is kept beside the new
mechanism.

| What | Before | Now | Where |
|---|---|---|---|
| Where the mechanism is written | In four files: inputs.md §1.2 to §1.4, chat.md §3 and §4, runtime.md §12, sidecar.md §4.4 | One file. The others say what is their own and point to it | delivery.md |
| A thing sent to an agent | A message had a `chat_delivery` row; an answer an `approval_receipt`; a stop and a close an `order_receipt`. Each had `progress` and `result` and its own rules | One row in `delivery`, one `state` of nine, for all four kinds, whoever wrote it | delivery.md §3; data.md §6.2 |
| The states | `accepted`, `not_accepted`; `confirmed`, `unconfirmed`; a fixed list of reason codes read together with them | `unclaimed`, `waiting`, `handed`, `taken`, `effect`, `no_effect`, `unknown`, `taken_back`, `moot`; a reason on an end | delivery.md §3 |
| Who changes a state | Described per kind, in prose, in several places | One table, rows 1 to 25 (with 6a, 6b, 6c, 14a, 17a, 18a), one actor per row. A state changes by a row of it or not at all | delivery.md §4 |
| When the daemon acts | It accepted a message when it saw the agent idle, and looked again when the agent became idle | **Arrival asks nothing about any agent.** The sidecar sends `take` with its situation; the daemon commits `handed` and then gives one | delivery.md §2; runtime.md §12.1 |
| What decides the next | The consumer walked the waiting inputs; chat's `next_for` chose by "P first, then channel heads, then `created_at` and `id`" | One query: the smallest order number, then the smallest arrival number, among those that fit the `take`. One partial index | delivery.md §6; data.md §6.2 |
| The order | A rule in code over channels and streams | Two stored integers. `order_no`: close 100, stop 200, answer 300, messages 1000 (the user, the system), 2000 (a manager), 3000 (a teamlead), 4000 (a worker), computed once when the thing is written. `arrival_no`: a counter of the side that keeps the delivery | delivery.md §6 |
| Where a message waits | In the database, and one more in the sidecar's memory (a held prompt, `busy`) | In the database only. The sidecar holds nothing it has not been given to act on now | sidecar.md §3, §4.4, §15 |
| "Took effect" for a message | At the prompt's echo (`confirmed`) | At the model's first output in the turn the message started (decision 107). The echo is `taken`. A turn that ends with no output: `no_effect` | delivery.md §5; sidecar.md §5.2 |
| A refusal by the harness | In doubt (`no_echo`), shown "cannot be confirmed" | `no_effect`, `refused`: known, shown "did not take effect" | delivery.md §5.1; sidecar.md §3.3 |
| A dead sidecar | The receipt stayed, and a rule per kind said what it became | The daemon reads the file of the dead generation and writes what the evidence shows, before the agent is started again. A file that cannot be read is no evidence: `unknown`, and the agent is started all the same | delivery.md §5.2; sidecar.md §4.2 |
| A close with no living sidecar | Settled by the launch's failure or by the sweep, per case | Not an exception: an attempt is made by whatever can touch the object, and what a dead generation left only the daemon can reach. `handed` first, then the sweep, then `effect` | delivery.md §9 |
| A role's message whose holder goes | Stayed accepted for the old holder | Back to `unclaimed` with its arrival number; the next holder gets it (decision 112) | delivery.md rows 3, 9 |
| After the user's stop | Not said | The agent takes the next waiting delivery by the ordinary rule (decision 110) | delivery.md §7 |
| Taking back | "Void": offered while there was no receipt | "Take back": offered for a waiting message only (decision 111); decided by the side that keeps it | delivery.md §4.2; inputs.md §1.5 |
| A failed message of an agent or of the system | Shown in the channel only | Whoever sent it is told by one system message, the user as an agent is; a message the system wrote has no sender (decisions 114, 117, 125; 115 is replaced) | delivery.md §10 |
| Waiting, on the page | "Not delivered" | "Not delivered", with the message's place in the line and how long it has waited; an agent held at an unconfirmed message says so (decision 109) | chat.md §3.2 |
| Resending | Once per message (decision 71) | **Not done** (decision 113). No transition, no route, no command, no button. The built `resend`, `resendable`, the port's `resent` and the column `message.resend_of` stay and are not offered | delivery.md §11; permissions.md W31 |
| Who owns it in the code | Chat owned `chat_delivery` and the hand-over; `inputs` the receipts; `agents` the walk | A module `delivery` in the binary owns the `delivery` table and is the only writer of a state. Chat knows no agent state; `agents` carries frames | code.md §2, §4.3 |

**Removed, by name.** Tables: `chat_delivery`, `approval_receipt`; the derived
`chat_settled` and `chat_settled_input`; the index `chat_delivery_busy`. `order_receipt`
stays for a sweep only; `gate_receipt` stays. Chat's interface: `waiting`, `next_for`,
`accept`, `reconciling`, `confirm`, `end_unconfirmed`, `turn_ended`, `in_progress`,
`answer_place`, and the types `Inputs`, `Target`, `Accept`, `Taken`, `Pending`,
`InProgress`. Chat's port: `receipt`, `put_receipt`, `bound_to`, `held`, `busy`,
`first_input`, `spoken_channels`, `head`, `settle`, `inputs_for`, `in_progress`.
**Stay** in the port: `posted_in` (a turn's reply reads it), `order_arrived` and
`place_arrived` (publication). Chat's indexes: `chat_delivery_agent`,
`chat_delivery_busy`, `chat_delivery_turn`, `chat_delivery_open` go with the table;
`message_spoken` and `message_timed` go with the hand-over order they served;
`message_side` **stays** (what names a side, after a mark: `addressed`). Protocol: the frame
`busy`; the held-prompt queue; a fresh `owed` that withdraws, and `Unwritten::Withdrawn`.
Codes: `not_issued`, `no_echo`, `agent_gone` as a delivery's reasons; `accepted`,
`not_accepted`, `confirmed`, `unconfirmed` as a delivery's states (a gate answer's and a
sweep's receipt keep their two columns). The acceptance items that tested the old layer
(R §9.1 items 17, 18, 19, 23, 24, 26, 27) are rewritten on the table. perf.md's ceiling
"late message bodies" is gone with the search it measured.

**Built code this changes**, so that the implementation is planned whole. The sidecar's
crate, file by file: sidecar.md §15.6; among it one piece of new work that is easy to
miss, **a reader of a dead generation's event rows in `file.rs`**. The agents module (its
branch, not merged): besides the walk (`hand_over`, `walk`, `waiting_page`,
`waiting_inputs`, `hand_inputs`, `hand_one`, `hand_key`, `hand_next`) and the pass
(`begin_paged`, `pass`, `pass_agents`), these belong to the old layer or change with it:
`Consumer::dispatch` (it becomes `owed`, `more`, `ask`), `step`, the `Lost` arm of `Owed`
with `receipt_targets`, `confirmed`, `end_delivery`, `settle_gone` (it becomes "settle
the dead generation from its file"), the trait's store-facing `owed` and `evidence`, the
types `Handed`, `Waiting`, `Walked`, `delivery_side`, `recipient`; in the stand-in:
`busy`, `holds`, `pending`, the `busy` field of `Effect::Prompt`, `prompt` beside
`write_prompt`, `dedupes_prompts`. New: the module `delivery` (code.md §4.3).

**Added.** The table `delivery`, the counter row `arrival`, the local `delivery_seen`;
the column `order_no` on `message`, `approval_answer` and `agent_order`; the frames
`take`, `more`, `used`; the outcome `refused`; doors 39 and 40 (R §3.3); permission rows
X5 to X8 rewritten.

**The sidecar's protocol stays version 1 and its file format 1.** Nothing has shipped, so
the changes are made in place; each one is listed in sidecar.md §15: what stays, what is
added, what changes meaning, what is removed, what becomes unused.

**Earlier decisions are not reopened.** Decisions 86 to 101, and 33, 83 and 85, are
expressed on the new mechanism where they touch it (delivery.md §7, §12). Decision 83's
"the queue is the sidecar's" is the one that changes: the sidecar still subscribes, and
holds no queue. Decision 71 is set aside by 113.

**Written as a whole, from base rules.** The user: «不要补丁式的不断叠加规则»; «不要有个
特殊情况就加个if，应该从整体思考基础规则是怎样的，用第一性原理». delivery.md was first written
as rules per situation, then patched by its review and by decisions 116 to 118. It is now
written once from seven base rules (what a delivery is, what its state means, who keeps
it, when an attempt is recorded, who may make it, the order, who learns). The 31 rows of
the transition table each name the base rule they are an instance of; the cases are one
table of consequences. The list of points "the page did not cover" is gone: each is a
consequence, or was cut. Three cells of the confirmed table do not follow from the base
rules and are marked as such (delivery.md §7.1).

**Decisions 116 to 118.** 116: "never interrupts a running turn", the manager's proposal
the user had agreed to on 2026-11-30, is reversed by the user (an earlier wording here said
it "was not the user's decision": wrong); "between turns" is the condition under which the sidecar asks, a message handed
is written also when a turn runs by then, and the later direction is that the condition
goes. 117 and 118 replace 115: whoever sent it learns that it did not get through.

**Decision 119: the base rule on attempts changed.** "At most one attempt" became "at
most one attempt that may have reached the object". Re-derived from it: row 14a and row
17's "no mark" (a message provably not written goes back to `waiting` with its numbers;
it was `no_effect`, `not_written`, and that reason is gone); no notice to its sender for
it; `handed_to` is cleared then. Not changed: what was written with an outcome not known
stays `unknown`; resending stays not done. One place did not derive then ("not written: not supported"; decision 122 removed it). One cost is known and accepted
(decision 123): after a loss of power that loses the sidecar's mark, one message can be
written twice (sidecar.md §4.1). It is not handled.

**Decision 120.** A stop that was written while its turn ended another way ends
`no_effect`, `ended_otherwise` (it was `moot`, `turn_ended`): row 14 and section 5.1 of
delivery.md. A stop not written because the turn had ended stays `moot`.

**Decision 121.** A stop may end `unknown` (written, then the harness died, the outcome
is in doubt, or the dead generation's file cannot be read); it was `moot`, `turn_ended`.
Rows 15, 17, 17a and 25 of delivery.md now cover a stop. A stop never written stays `moot`.

**Decision 122.** The sidecar states in `hello` what it can carry out (`carries`: kinds of
request, shapes of answer), and the daemon hands it nothing else: such a delivery waits
and the page says why. Removed: the outcome "not written: not supported"
(`How::not_supported`, the `no_effect` reason `not_supported`, its row in sidecar.md
3.2's table, where a request the sidecar cannot read is now a fault that is logged). With
it nothing in delivery.md's table is left that does not follow from the base rules.

**Decision 124.** What the user sent and did not get through leaves "needs you" when the
user has read it; no condition by kind; nothing is deleted. Where "read" is recorded is
open: `chat_read` cannot carry it as it stands (delivery.md §10), and no table was added.

**Decision 125.** The user is told as an agent is: one system message to the sender, by
row 24, which now covers every kind and both senders. "Needs you" has three kinds again;
a failed thing is there only as its unread notice, and `chat_read` is unchanged. The
place of the notice for an answer, a stop or a close is proposed.

**After the review of the base rules.** Its findings were applied as changes of the base
rules, not as rows. B5 gained "only when no other attempt of that kind on that object is
in progress, which the keeper knows from its own rows" (a second stop of one turn now
waits; the four condition cells keep only the object's condition). B1: the other three
kinds' object is gone when a close of the agent's present generation has arrived, so a
close that waits was not attempted and can be taken back; a role is gone when its intent
is; a role's object is fixed at the claim. B4: that an attempt was recorded and not made
stays known (`handed_to` kept, `not_made` counted), and the delivery waits for a later
generation, never the one that reported; so a sidecar reports a request it cannot read
("not written: cannot read"). B3 says that "to known true only" is a choice. A turn whose
end was not seen and showed no output is `unknown` whoever ended the harness (the reason
`closed` of `no_effect` is gone). Row 6c also from `waiting`; row 9 also from `unclaimed`.
`carries`: what changes an attempt is a new name, never a field. The claim "no endless
loop" now says what is shown: none within a generation; across generations the returns
are not bounded, and stay so for now (the user's decision 126).

**Rows of the transition table beyond the page's**: 6c (a close of a generation already
closed), 14a (a message handed and not written: back to `waiting`), 17a (a new page machine that cannot read
the old one's file), 18a (the daemon's own close ends on `Swept`; row 18 is now only its
`handed`). Changed: 7 and 3 read a take-back first; 16 also for a message that met a
close; 17 (an unreadable file is `unknown` and never holds the agent); 24 (a message an
agent sent); 25 (only `used` or an answer's proof; no arrow back to `taken`).

**After revision 3.5: the user's decisions 129 to 135** (to-dos, an intent's size, a line's
branch, archive and restore, the record card of a start).

| What | Before | Now | Where |
|---|---|---|---|
| `todo` | The manager's own notes of what is unfinished: a text, `open` / `done` | The project's roadmap, what has not started: a title, a text, a size, a place in the order, who added it; `open` / `started` / `archived` (decision 132); an archived one goes back to `open`, at the end of the order, by `todo restore` (decision 135). `todo start` makes an intent draft from it in one transaction and posts a record card in the project channel, whoever starts it (decision 134). The manager's notes are rows of it | R §5.1; data.md §6.1; permissions.md W18, W18a, R21; chat.md §7 |
| An intent's size | Not there | `intent.size`: `S` / `M` / `L` or none, from its to-do or set on the intent. No tags, no kind | R §5.1; data.md §6.1, §6.4 |
| A line's branch | Not checked | Checked when written: never its base; `feat/`, `fix/`, `chore/` or `spike/` and a name. No kind column: the prefix is the kind | R §5.3; permissions.md T2 |
| A spike | Not there | A line whose branch is `spike/…`. `merge request` refuses it; it is closed with what was learned | R §5.3, §5.6; permissions.md T12 |

**After revision 3.5: the user's decisions 136 and 138 to 143** (the page and its client),
and N4's plan.

| What | Before | Now | Where |
|---|---|---|---|
| A desktop shell | "Not in N4" (page.md 16); Tauri a candidate, not decided | In N4: a Tauri 2 window that loads the page from the daemon and holds nothing of the product (decisions 138, 140) | client.md; R §8 |
| A terminal | None anywhere in the new system | None on the page, as before. The client has one of its own: the user's plain login shell in a pty the client owns, reachable by the client's bundled view alone (decisions 139, 142) | client.md §4 |
| How the page gets data | Through the API, not stated as a rule | Only through `/api`, on the origin that serves its files; no mock inside the page (decision 141) | page.md 17 (P7), 21.1 |
| The daemon not running | Not said | The client says so and can start it (decision 142) | client.md §3 |
| Packages | Not said | Two: the core everywhere, the client where a window is wanted (decision 143) | client.md §5 |
| A bare URL in a message | The present rule's own pattern | The earlier of the CJK boundary rule and a library's answer (decision 136) | page.md 2, 21.4 |
| N4's plan | One row of R §9.2 | page.md section 21: the slices, the local API by slice, the four changes to fixed files (three reads and a field in chat.md 4; notices that say where in code.md 4.5; permissions.md R24 widened; presentation.md's colour roles), each written into its file by the slice that builds it | page.md 21 |
| Who builds `inputs`, the output reads and `head` | N1 (never built) and N2.5 | N4's slices A2 and A4, on the fake harness; N2.5 stays as the acceptance with a real Codex | page.md 21.1, 21.3; sidecar.md 14.1 |
| A response's authorization | By the route's row | Part by part: a base and named additions, each by its row; what a caller may not read is absent | page.md 21.2 rule 1 |
| The user's standing | runtime.md 4.1's rows | The same, spelled out as one path: made in the token table, held as one file, proved under the marker, a session by a one-time code, and a client that builds each command's environment | page.md 21.2 rule 2; client.md §3 |
| A remote browser | Named, with no way in | An ssh forward of the daemon's port; a loopback Host on any port | page.md 21.2 rule 2 |
| The page's session | A cookie (runtime.md 4.1) | A token the page's origin holds and sends in a header; the change stream read by `fetch`. A cookie is a host's and would reach every other loopback port | page.md 21.2 rule 2 |
| A card's record | With its message | A part by the record's own row; without it, the card's kind and id only | page.md 21.2 rule 1 |
| The user's decisions 146 to 153 | Open questions of the plan | The terminal docked at the window's bottom; linkify-it; idle CPU at most 1 % of a core in WebKit, blocking; the orange hint past 30 s; a command for the user as a gate; the daemon's memory recorded; the first client unsigned and for macOS | R §3.4; client.md §2, §5; page.md 5.3, 8.2, 21.4, 21.7 |
| A paged read | Each read said its own | One snapshot with a position; its reader goes on to the end; the change stream is subscribed anew at every connection and every open view read again | page.md 21.2 rule 4 |

# Revision 3.4

One thing: the user's decision 57. **A project may have several repositories.** A project
with one repository is a list of one; there is no special case.

| What | Before | Now | Where |
|---|---|---|---|
| A project's code source | Three columns of `project`: one source per project | A table `repository` in the project stream: `project_id`, `name`, `source_kind`, `source`, `source_machine?`, `state`. Each repository has its own source, a remote URL or a local path | data.md §2 (the writer matrix), §6.1 |
| A line | A branch | A branch **in one repository**: `line.repository_id`, set when the line is made and not changed. An intent may have lines in several repositories | data.md §6.2; permissions.md T2 |
| A merge request and its result | Followed their line | The same, and each carries `repository_id` | data.md §6.2; R §5.6 |
| The fixed place | `<data>/repos/<project>/` | `<data>/repos/<project>/<repository>/`. `.local/` stays at the project's level, a convention only | data.md §6.1; runtime.md §7 |
| A local path | The whole project lived on one machine; a delegation was refused elsewhere (W12) | The repository lives on one machine. `line add` refuses a line in it on any other machine. So an intent that needs it is delegated to that machine, and no intent can use local-path repositories of two machines. Delegation checks nothing about repositories | data.md §6.1; permissions.md W12, T2; R §10.6, §11 item 1c |
| The merge queue | The project's | The project's, **across its repositories**, each entry with its repository. The manager orders merges across them (the user's example: three repositories whose CI/CD share one environment). Still nothing enforced | R §5.6; permissions.md R9; runtime.md §7 (the manager's brief) |
| A change that spans repositories | — | Not merged atomically, and not solved: several requests, shown together for the intent; the manager coordinates | R §5.6, §10.6a |
| A diff on the page | Run at the project's place | Run at the place of **the line's repository**, on the line's team's machine | permissions.md R17, P11; sync.md §7 |
| The teamlead's brief | "Where the project's code is" | Each repository's name and place on this machine, and which cannot be used here | runtime.md §7 |
| Permission rows naming a code source | W1 (with the project), W3 (`project edit --source`), R2 | W1 makes a project without a source; W3 is `project repo add / edit / remove`; R2a reads the list of repositories | permissions.md §3, §6 |
| Commands | — | `project repo add \| edit \| remove`; `line add --repository` | runtime.md §11 |
| N1's acceptance | A project with its code source | Item 8: two repositories, lines in each, the local-path refusal, a list of one through the same commands, the brief's places. Item 12: the queue across repositories, an intent's requests together, one merged and one failed | R §9.1 |
| The one-way doors | Door 32 said "one code source" | Door 32 reworded; door 36 added | R §3.3 |

Also confirmed in the text, as the manager's reading the user did not object to: a
`merge done` without a turn is recorded and shown as such, not refused (R §5.6, §11 item 1b;
permissions.md T13a).

**Added after, the user's decision 58: the layout of the fixed place.** One `.local/` at the
project's level (by convention `.local/<repository>/` for one repository's own files, and
what several share directly in it; nothing reads it); `<repository>/` is the base clone,
used only to fetch and never worked in; `<repository>.worktrees/` holds the worktrees the
teamlead makes. For a local path the base is that path and the worktrees go in the same
place. Written in data.md §6.1 and in runtime.md §7 (where an agent works; the teamlead's
brief). Nothing else changed.

**Added after, the user's decision 61: one form for a delivered message.**

| What | Before | Now | Where |
|---|---|---|---|
| How a message is given to an agent | A first line, then others' text passed through "the one quoting function" (quote marks, folded into one line, quote characters replaced) | A head written by workriver (who said it, the sender's role from workriver's records, the place, the message's id), then the text as it is, line breaks kept | chat.md §3.2 |
| "Instruction" against "content" | Told apart by the product | No such distinction and no table of whose word counts as what. Whose word an agent follows is in the agents' guides | chat.md §3.2; runtime.md §11 |
| What is still removed from a text | — | Only characters that hide text or reverse its display order, so that the page and the agent see the same | chat.md §3.2 |
| A system notice that carries someone's words | — | Names their author in the same way | chat.md §3.2 |
| `server/delivery/quote.rs` as material | Carried over as the one quoting function | Not carried over as it is; only that removal is material | code.md §3 |

The user's reason: a model that cannot tell "this message claims to be the user" from the
sender workriver named should be replaced, not fenced; and defences against a
prompt-injected, malicious agent are not built.

**Added after, the user's decision 67: storage behind ports.** The user's words:
«按adapter模式做。 我想的是以后更容易拓展到cloud，那时候用一个共同的aurora，然后把同步机制扔掉就行了», and on
what would be thrown away: «页面机器拉取并同步各个机器的sqllite-》相当于手写分布式的这部分».

| What | Before | Now | Where |
|---|---|---|---|
| How a domain reaches storage | It wrote SQL inside the store's write transaction; the store re-exported `rusqlite` to the layers above | Each owner defines its own storage port in its own terms; its logic depends on the port only. No generic database layer | code.md §4.1 rule 6, §4.5 |
| Who sees SQLite | Every domain module | The owner's `sqlite` submodule (chat's module `sqlite`), `sync`, and `node`. `workriver-store` is unchanged, under the adapters | code.md §4.2, §4.5 |
| One write over two owners (an input and its message) | The caller passed the store's `WriteTx` | The caller passes an opaque unit of work, `B::Unit`; a read, `B::View`. Domain logic is generic over the backend, so it cannot use the handle for SQL | code.md §4.5 item 3; chat.md §4; data.md §4 |
| Crates | Four; chat on the store | Five: `workriver-unit` (the two handles, nothing that reads or writes); chat on it, and on the store in its adapter alone | code.md §4.2 |
| What a unit carries | "The stream and the principal" | The side it was opened for (`Project`, or a machine); no principal (the store built in N1 takes none) | code.md §4.5; chat.md §4 |
| Streams, packets and watermarks, the one-writing-machine rule (`owner`) | Named by the domains | The SQLite adapter's alone (confirmed by the user). A port says who is responsible for a record: a side, or a field named for the fact; a receipt read returns only the responsible side's | code.md §4.5 items 4, 5; data.md §4 |
| The old `ports/` under "Goes" | Read as "no ports" | The present one port for everything goes; one port per owner comes | code.md §3 |
| The exchange between machines | A module among the others | `sync` and `link` belong to the SQLite backend, have no port, and are in no port's signature | code.md §4.5 item 4 |
| Change notices | By table name | In the owner's terms; the adapter maps its tables | code.md §4.5 item 3 |
| The review checklist | Rows 1, 6, 9 | Reworded; row 16 added | code.md §5 |
| The one-way doors | — | Door 37; door 9 reworded | R §3.3 |

**Added after, the two reviews of "storage behind ports" and the user's decision 70.** The
architecture review found the direction right, with two blocking points; the over-design
check proposed concrete types in place of traits. The user's words: «按照fable的吧。
我考虑的是sqlite和云原生两种模式同时存在，agy的方案就难以应对» (Follow the architecture review. I have in
mind SQLite and a cloud-native mode existing at the same time; the other proposal can hardly
serve that.) So the traits stay and two backends must be able to stand in one codebase.

| What | Before | Now | Where |
|---|---|---|---|
| The shape of a port | `trait InputsStore<B: Backend>`, a port object per owner; how `Chat<B>` got its port was unsaid | A trait on the backend, `trait InputsStore: Backend`, implemented for `Sqlite` in the owner's `sqlite.rs`. Logic has one parameter and holds no port object | code.md §4.5 item 2; chat.md §4 |
| Where the SQLite backend's types live | Nowhere: "`Unit` is the store's `WriteTx`", the store unchanged and depending on none of ours | In `workriver-store`, which depends on `workriver-unit` and exports `Sqlite`, its unit and its view. Not a sixth crate: the backend needs the `Commit` and an apply's connection, both inside the store; a second backend depends on `workriver-unit` alone either way. The backend, not `node`, receives the `Commit` | code.md §4.2, §4.5 item 3 |
| The closure of a unit | `FnOnce` | `Fn`: a backend may run it again after a rolled-back run; it has no effect outside its unit; an error it returns is not run again | code.md §4.5 item 3 |
| `Fault` | No kind | `Unavailable` (nothing written, may succeed later), `Broken` (the storage is wrong); no backend's type | code.md §4.5 item 3 |
| Sync or async | Unsaid | Ports and closures are synchronous; units run on blocking threads; an asynchronous database client waits behind the same ports | code.md §4.5 item 3 |
| Change notices | "The adapter maps its tables when it registers them; `node` turns the `Commit` into notices" | The backend's obligation: every committed change, by this process or not, yields the owner's notice, after commit, never less than changed. The type is the owner's, beside its port; delivered through the port's `watch`, which `node` connects. Under SQLite one function per adapter from a `Commit`'s table names; no registration, nothing in `node` | code.md §4.5 item 3; data.md §4 |
| `Side` | "Not a stream"; `Backend::side(unit)` | Said plainly: under SQLite it is the stream in the model's words. No accessor on the trait | code.md §4.5 item 3 |
| `link` | "Removed whole" with the SQLite backend | Stays: only `sync`'s use of it goes. Fetches of diffs, attachments and output use it whatever the database is | code.md §4.3, §4.5 item 4 |
| `counter` | `projects`' table, moved by `inputs`' port | `inputs`' table | code.md §4.3, §4.5 item 1 |
| What a method needs of the backend | Unsaid | A `Needs:` doc line on such a method | code.md §4.5 item 3, checklist row 16 |
| The SQLite rule | Forbade the sidecar's output file as worded | About the main database; the output file is the sidecar crate's own | code.md §4.1 rule 6, checklist row 9 |
| Door 37, checklist row 16 | Named the mechanism (generic over the backend, the opaque handle) | Name the boundary: what an owner's logic may not see, and that two backends can stand in one codebase | R §3.3; code.md §5 |
| Wording | The old terms in places | `Routing.side` is `workriver-unit`'s `Side`; the backend names the stream; inputs.md 1, 1.1, 1.6; N1's acceptance | chat.md §4; data.md §4; inputs.md §1; R §9.1 |

Rejected by the user's decision above, and not applied: the over-design check's first three
points (no `Backend` trait and no type parameter; no `workriver-unit` crate; concrete
per-owner store types in place of port traits). Taken from it: the door and the checklist
name the boundary and not the mechanism; the notice mapping and the framing of `Side` are
made smaller. Nothing of a cloud backend is designed beyond what the table says.

**Added after, the three reviews of the chat crate (architecture, code, robustness) and
the architecture review of the access slice (what `access` builds for chat).** No
user decision changes. Chat's interface (chat.md section 4, a one-way door) is widened by
what the inputs slice cannot be written without, and the readings the crate had to make
are in the text.

| What | Before | Now | Where |
|---|---|---|---|
| A storage port from outside its owner | Its methods were public methods of the backend: any crate could write a message or a receipt around chat's rules, or implement the port | Callable and implementable only inside the owner; the public name is a bound | code.md §4.5 item 2, checklist row 16; chat.md §4 |
| Accepting a delivery that has its receipt | Unsaid; the crate answered "accepted" to anyone, a newer generation included | Nothing is written; the answer is the receipt as it is, and the runtime never prompts on `Already`. Reconciling may issue for the same live generation. An accepted delivery never moves | chat.md §3.2, §4 (`Taken`) |
| Two deliveries for one agent | "Never handed over while an earlier one is accepted and not yet issued", held by `next_for` alone | One delivery in progress per agent (`accepted`, or `unconfirmed` with no reason), checked in the accepting transaction, serial per agent; the other acceptance answers "later" and writes nothing | chat.md §3.2, §4; inputs.md §1.6 |
| "Project state is current" and messages | The predicate was the caller's to apply to the one message `next_for` returned, so a held input hid a team's own message behind it | The caller passes the predicate; held, messages written in P are neither offered nor accepted, and the machine-stream messages go on | chat.md §3.2, §4 (`Inputs`, `Pending.input`); inputs.md §1.6 |
| A delivery in progress after a restart | No function returned it | `in_progress(side)`: at most one per agent, each saying whether its message is still here | chat.md §3.2, §4 |
| `input_lost` | Not reachable: a receipt was found through its message | A receipt outlives its message; the functions after an acceptance work without it | chat.md §3.2, §4; inputs.md §1.4 |
| `unconfirmed` with no reason | No function entered it | `reconciling`; `end_unconfirmed` ends it, or `accepted`, with a reason | chat.md §3.2, §4 |
| Evidence after a final receipt | Unsaid; a `not_issued` could become `confirmed` | A table: `no_echo` and `agent_gone` may be promoted; `not_issued`, `input_lost` and `not_accepted` never change | chat.md §3.2 |
| A refusal with no agent (`no_target`, a stopped team's owner) | The receipt needed an agent and a generation | Both empty in such a refusal; `accept` takes no target then | chat.md §3.2, §4 (`Target`) |
| Resend | Nothing set `resend_of` | `resend`: the user's own message, the receipt checked in the unit, the same place, text and recipient (a role resolved anew), a new `ord` | chat.md §4; inputs.md §1.4 |
| `ord` of a message | "Every message written in P has an `ord`", held by nobody | And no other has one; the port's write refuses either mismatch | chat.md §2, §4 |
| The unplaced tail | "Shown at the end"; returned whole | In `ord` order, in pages with the rest, through one opaque cursor | chat.md §3.1, §4 (`read`) |
| Placing a backlog | One call, one transaction | At most `limit` a call, over the channels the side orders | chat.md §3.1, §4 (`order_arrived`) |
| What a scope is | `Places`, unspecified; the chat crate built a list of areas, each with its project and team's machine; `access` built a rule with no room for those two | A rule (`Places`: all, a project, an intent, a thread). Chat asks the two facts of one intent channel through `team_of`, given by `node`, answered by `work`. The types are chat's and `access` builds them; the ids are one type each, in `workriver-unit` | chat.md §4; code.md §4.2 |
| The scope of a recipient | Only from a caller's principal | `access` builds it from the agent's row and blind task; no principal is made | chat.md §5 |
| An agent's post with no place | Resolved inside `post`, so it could not be authorized or routed first | `answer_place` first; `post` always takes a place | chat.md §3.2, §4 |
| The user's post without an @; whom an author may reach | Written in `access` and again in chat | In `access` alone; chat checks that the routing fits and that a post of the user has a recipient | chat.md §2 |
| The readings written in | `Scope` without the page machine; `Routing` without `ord`; `turn_ended` without the sidecar's statement; `subscribe` filtered and unfailing; the head's role "from the records"; a role's holder unsaid | `Scope.hub`; `Routing.ord`; `Posts`; `subscribe` for the user, its notice unfiltered, one pending; the caller passes the role; which messages wait for an agent, resting on section 5; the cleaning at the post, the empty text refused, the long text's cut, the page limit, a read position that never moves back; what the adapter hands to `node` | chat.md §2, §3.2, §3.3, §4, §5 |

After review, each port method takes the owner's witness. Chat reads waiting messages by side and `ord`.
The delivery and resend rules are in [chat.md](chat.md) sections 3.2 and 4.

- **Resend more than once.** Each message can be resent once. The resend can itself be
  resent if it qualifies (decided so by the user, 2026-12-02).
- **Resend of a message the user did not write.** Only the user's own messages qualify
  (decided so by the user, 2026-12-02).

**Added after, the three reviews of work and merges (architecture, robustness, code).** The
text was silent, or said two things, where the slice was built. No decision of the user
changes; the merge rules stay the user's (the team merges and records; the manager orders;
the product records and shows and enforces nothing).

| What | Before | Now | Where |
|---|---|---|---|
| An effect outside the database (spawn the teamlead, close a stopped team's agents) | Followed from the write's return value; lost with a crash after the commit | Read from rows: a process to spawn is an agent row `starting` with no spawn made, found by `agents`; an agent to close is one not `closed` in a `stopped` team, found by `work` and closed through `agents`. A return value only says where to look | code.md §2 rule 6 and the rows of `work` and `agents`; R §5.2; permissions.md X1, X2, X25 |
| Stopping a team | "Asks the runtime to close its agents; `team.stopped`" as one step | `stopped` first, alone (the fence closes at once); the closes are a second target of X2, with no gate, also at the daemon's start; run again it names only the agents still not closed | R §5.2; permissions.md X2 |
| A start request while a launch is under way | Unsaid; a second claim was possible | While the teamlead's row is `starting`, X1 only takes `team.tried` up; one launch answers for both | R §5.2; permissions.md X1 |
| A failed new start of a `working` team's teamlead | X11: `team.failed` for a teamlead, whatever the team's state; the diagram has no such arrow | Only a `starting` team becomes `failed`. A `working` team stays `working`; the reason is kept in `team.fail_reason` and shown with "Stuck" | R §5.2 (and its table); permissions.md X11; data.md §6.2 `team` |
| `intent start-again` on a team that ended | Accepted for any closed teamlead, a finished team's included | Refused for a `finished` or `stopped` team as synced; a crossing starts nothing. A manager is refused for a teamlead the user closed whatever the team's state | R §5.2; permissions.md W13 |
| A gate made to wait | No state required | The intent delegated to this machine and its team `working`, in the writing transaction | R §5.4; permissions.md X17; code.md §2 |
| A blind review and the teamlead | T8 let the teamlead start any unassigned task | A blind review's agent is a worker, never the teamlead (T6 and T8 refuse) | R §5.4; permissions.md T6, T8 |
| Changing a task's agent | No state said | Only while `todo` or `doing` | R §5.4; permissions.md T6 |
| Whether a result had the turn | Worked out from the `merge` row when read, so a later turn rewrote it | `merge_result.with_turn`: the team's copy of the `merge` row in the result's transaction, written once | R §5.6; data.md §6.2; permissions.md T13a, R9 |
| The queue's order | "The manager gives it a place in the order", with no column (`merge.rank` had been removed as unused) | `merge.queue_no`, taken by `merge queue` on the page machine; the queue is read by it across intents and repositories; requests not queued come after | R §5.6; data.md §6.1 `merge`; permissions.md W19, R9 |
| An accepted finding's fix | "Whose fix task is not delivered", one task | Handled when any task whose `cause` it is is delivered; `fix_task_id` is for display | R §5.6; data.md §6.2 `finding` |
| A request whose line is not in this copy | Unsaid; read as no reviews and zero findings | "Reviews not available" for that entry | R §5.6; permissions.md R9 |
| `evidence`, `note` | "As revision 3" | Written out; `evidence.agent_id` (R8 rests on it); an attached file waits for attachments | data.md §6.2 |
| `merges` called by `work` | "A line's closing, a team's finish" | A team's finish only | code.md §4.3 |
| A record's post made by an agent's command | Turn unsaid | The author's turn by the rule of any post; workriver's own posts carry none | chat.md §4 |
| Abandon and supersede | The notice to the teamlead was in chat.md §7 only | Named in the rows | permissions.md W14, W15 |
| R7, R8 | "Delivery note"; a blind task's `cause` unsaid | The note's text; the causing finding's id is returned | permissions.md R7, R8 |

The follow-up review clarified launch and close recovery, the intent row, blind reviews and
queue ties, and added seven N1 acceptance cases. The `commit_link` table was not in N1 and came with a task's commits (task-panel.md 2.14).

**Were open, for the user; both answered on 2026-12-02** (below):

- **Moving a request within the queue.** Not needed: the user never asked for a queue, and
  `merge queue`, `merge turn` and `merge return` are not in this version's command line.
- **How a review round is counted.** It is not counted: «去掉，自己数一下就知道的东西».

**Added after, the three reviews of the agents module (architecture, robustness, code),
and what the rounds on work, merges and the wiring owed.** The reviews' P1 findings come
from six causes; the text was silent on each. No decision of the user changes, and none of
the fixed parts: the tokens, the action record and its three states, the tuple (agent,
generation, turn).

| What | Before | Now | Where |
|---|---|---|---|
| What serializes work on one agent | Unsaid; "no spawn of this daemon under way" was the daemon's memory | Four things: the row is decided in the unit that writes it (`Needs:` the row read cannot change before the commit); a reaction's conditions are checked in the last unit before the effect; one step at a time per agent in its machine's daemon, holding no fact; under it the sidecar's instance lock and action record. A second backend gives the `Needs:` only | runtime.md §12.1, §3; code.md §2 rule 7, §4.3; permissions.md X8, X25 |
| A spawn that returns to a row no longer `starting` | "Is ended" | Ended only when the row says the claim is gone (a close accepted for that generation, or a later one); a row already up was completed by another run | runtime.md §12.1; permissions.md X11 |
| A pass over several rows | Unsaid | Each target on its own; a fault for one leaves that one for the next run | code.md §2 rule 7 |
| What a notice may change | 7.1's three conditions only | A table: notice kind, what it may change, what it must match (its turn against the row's, the row's state). An earlier turn's end or `idle` does not move the row; a `closed` is recorded once per generation; the binding is the latest `hello`'s. The position in the event log stays N2's and is added to the table | runtime.md §12.3; permissions.md §7.1, S1, S7, X18 |
| What is owed for an earlier generation | Unsaid; a close owed for generation 1 was lost when 2 was claimed | Nothing ever is: a new generation is claimed only when the present one is known dead or its close is accounted for. A process of a generation the row has left is a leftover | runtime.md §12.4; data.md §6.2 `agent`; inputs.md §2.4; permissions.md X12, T17 |
| "Closed by the user" | Read from `state = closed` | The fence: a close accepted for the present generation, whatever the state. While it is owed, or the row is `lost`, X1 neither claims nor takes `tried` up | runtime.md §12.4; R §5.2; permissions.md X1, X10; code.md §2 |
| The user's close on a fence that is not the user's | Unsaid; it was lost | It takes the fence over; X24 is read from the row | runtime.md §12.4; inputs.md §2.4; permissions.md X24 |
| Liveness | "Whether a sidecar is up", two answers | Three: alive, dead (known), not known. A table of what each caller does; not known leads to nothing that cannot be taken back; the check never writes `idle` or `working` | runtime.md §12.2, §7; inputs.md §1.4 |
| `asked` | Named an action only | Asked of one agent and generation; read from that agent's file when no sidecar is connected; a sweep's record is the daemon's own | runtime.md §2, §12.2 |
| When a prompt may be issued | "When it is idle", from the daemon's row | Two places: the accepting unit (idle, no close accepted, the team not stopped), and the sidecar at the write, which answers `busy` and marks nothing while a turn runs. A repeat of a `possibly_issued` prompt is the sidecar's to decide | runtime.md §2, §12.5; inputs.md §1.4; permissions.md X8 |
| A teamlead's stop or close | A receipt "of its own"; when it is written unsaid | Written `accepted` in the command's unit, with the fence for a close, before anything is sent. workriver's own close: the fence is the row | runtime.md §12.6; inputs.md §2.4; permissions.md X23 |
| What stays in doubt | Unsaid; nothing asked again | Asked again at the daemon's start, when the sidecar connects, and at a deadline `agents` keeps. A runtime call returns within a bound | runtime.md §12.1; code.md §2 |
| The reminders | The table | What they look at; one per `doing` task (the row's subject is the task); none for an agent with a close accepted or in a stopped team, nor for a teamlead while a gate of its intent waits; each said once until something new comes to the agent; all checked in the writing unit | runtime.md §6; data.md §6.2 `reminder`; permissions.md X14 |
| Quota | One sentence | A later notice fills the time and posts nothing; the teamlead's own goes to the manager | runtime.md §6, §12.3 |
| `agent` columns | `close_outcome` "JSON"; no `start_error` | `start_error`; `close_outcome` is three lists for `closed_generation` alone; `runs_model` and `runs_version` are emptied by a new generation, `session` kept | data.md §6.2 |
| Tokens | Ended by a new generation or a close | Also: one live pair per generation; issuing again ends the pair before | runtime.md §4.1 |
| The fence's owner | "The close fence" under `inputs` | `agents`' columns and function, called in `inputs`' accepting unit | code.md §4.3 |
| `node`'s runtime | Unsaid | Given by its caller, no default; the stand-in is for tests only | code.md §4.3; R §9.1 |
| The user's start after the user's close | `start_try` above `closed_try` and `start_by` is `human`; a later request by the manager hid the user's | `intent.human_try`, the user's own request, above `closed_try`. A request that may not start the team is taken up | R §5.2; data.md §6.1 `intent`; permissions.md X1; code.md §2; inputs.md §2.4 |
| Paged reads | Unsaid | One rule for every paged read: a position the read returns, exactly once for a row that stays, at most once for one that moves, visibility before the limit, each page seeks; `intent.ranked_no`; the queue tail's cost and its accepted ceiling | code.md §4.6; data.md §6.1 `intent`; R §5.6 |
| Several messages' beginnings | `full`, one message whole | `beginnings`: by id, the scope checked for each message, the ones not readable or not here left out | chat.md §4 |
| `access` and `projects` | Unsaid | `access` reads `projects` for the page machine; every command of `work` and `merges` needs a `hub` row | code.md §4.3 |

**After review of the agents text:** runtime.md §12 and its restatements clarify prompt writes and retries, reconnect and close notices, the one-daemon premise and liveness. The three questions below were answered by the user on 2026-12-02.

- **A manager whose launch failed** (a model the harness refuses). The earlier text left a
  teamlead whose last start failed to `intent start-again` and said nothing about a
  manager; the build tried again at every run. Either the same as a teamlead: it stays `stopped`
  with the reason until `project start-again` (the row then keeps the try it failed at); or
  it is tried again when the page service starts. Recommended: the first. **Decided: the
  first** («a吧»).
- **A delivery accepted, not yet written, whose recipient was given a blind review
  meanwhile.** **Gone**: a blind review's worker is made new for it, so nothing accepted
  earlier can be waiting for it (below).
- **An idle worker with a task assigned and not started.** The table of reminders had no
  row for it and the text said: no reminder. **Decided: the other reading**, it is reminded
  in that task's thread as for a task it is doing («b 我觉得b逻辑上更简单»).

Chat's hand-over bounds, their lifetime under replacement, the input counter and the answering side are recorded in data.md §§5.4, 6.1, 6.3, chat.md §§3–4 and code.md §§4.2, 5. The two measured ceilings are in perf.md §6 and the emergency hand-over case in R §9.2.

**Added after, the user's decisions of 2026-12-02.** One changes the model (78: a blind
review gets a worker made for it); the others are answers to what was pending. The user's
words are in R §3.4.

*Decision 78, blind.* «task assign的时候假如是盲审强制创建新的worker呢»; «可以»; «不对；盲审以后
改成"指派时强制新建 worker"现在做；sandbox现在不做».

| What | Before | Now | Where |
|---|---|---|---|
| What "blind" is | A state of a worker: it was a blind worker while it held an undelivered blind review, and an ordinary worker again after delivering | An attribute of the agent's row, `agent.blind_task_id`, written when the row is made and never changed. A blind worker is one for its whole life | data.md §6.2 `agent`; R §3.3 door 38, §2 |
| The principal `blind worker` | Bound from the agent's row and a search for an undelivered blind task | Bound from the row alone | permissions.md §2 |
| Assigning a blind review | `task assign` to an existing worker, with limits (a worker, never the teamlead, no other undelivered blind review) | `task assign TASK --new NAME --harness H [--model M] [--dir D]`: one unit makes the worker (a claim, spawned by X25 like any other) and gives it the task. The worker needs an installed harness and a free name; the review must be unassigned (82). The plain form refuses a blind review, and refuses a blind worker for any task | permissions.md T5, T6, T6a, T14; runtime.md §9, §11; code.md §4.3; R §5.4 |
| Why a form of `task assign` and not of `agent start` | — | The smaller change: the task already says it is blind, so the command that resolves the task picks the form; `agent start` keeps "assigns no task" and gets no option that marks an agent; no agent can be made blind without its task | runtime.md §11; R §11 item 6 |
| Its scope | One thread until it delivered, then its intent's | One thread for its whole life; after delivering it stays for questions there until the teamlead closes it | chat.md §5; permissions.md T19, R8, R18; runtime.md §7 |
| `task start`, `task deliver`, annotate | "Its task", with "the blind limit as T6" on a start | Its one blind task, under the task state required by each operation | permissions.md T8–T10 |
| A message that @s it elsewhere | `not_visible`, "during its review", "@ it later" | `not_visible`, always: "it sees only its review's thread"; written there instead | inputs.md §1.2; chat.md §3.2, §5 |
| The recipient's scope at a hand-over | Asked at acceptance and again before the prompt is written, on every retry | Asked at acceptance only: an agent's scope does not change in its life | chat.md §3.2; runtime.md §12.5; permissions.md X8; R door 20 |
| Reminders and quota for it | Unsaid | The same two cases as any worker; after delivering, the teamlead is told it is kept for questions and can be closed. A quota notice goes to its review's thread | runtime.md §6 |
| The page (direction) | Unsaid | A blind worker is marked, with its review; a blind review names its worker | R §8 |
| N1's acceptance | The teamlead and a blind review; "an agent that became blind in between" | Item 13a, the worker made for a review, before and after delivery; items 10 and 17 reworded | R §9.1; permissions.md §8 |
| The cost | — | A new agent per blind review, held until closed | R §10 item 18 |

Removed, not kept as dead text:

- permissions.md §2: "a worker that holds an undelivered blind review (at most one)"; `scope_of` reading "any undelivered blind task".
- permissions.md T6: "the agent is a worker, never the teamlead, and holds no other undelivered blind review"; T8: "the blind limit as T6".
- permissions.md §8: "an agent given a blind review while holding ordinary tasks; the same agent after delivering".
- chat.md §5: "a worker holding a blind review not yet delivered"; "an agent holds at most one undelivered blind review; `task assign` and `task start` refuse a second"; "after it delivers it is an ordinary worker"; the delivery accepted and unwritten when the review was assigned.
- chat.md §3.2: "accepting asks the scope again" as a second asking (it is the one check now).
- runtime.md §12.5 and code.md §2: the recipient's scope in the checks before a write; the bullet on a blind review assigned between acceptance and the write.
- R §5.4: "until delivered"; "at most one undelivered blind review"; the paragraph on the teamlead as a blind review's agent (the plain assign now refuses every agent). R §9.1 item 17: "an agent that became blind in between". R §12: the question of the unwritten delivery.

*Later, no design.* The user: «现在intent里的sandbox agent也可以用同样的机制，sandbox是切断网络等隔离
起来绝对防止信息外发». A sandbox agent can later be made by the same mechanism (an agent made
for a purpose, with fixed properties in its row). Noted in R §9.2; nothing else.

*The other decisions.*

| # | What | Before | Now | Where |
|---|---|---|---|---|
| 71 | Resend | Once per message and only the user's own, both "pending" | The same, decided; the marks are gone. The resend may be resent in turn | inputs.md §1.4; chat.md §4; permissions.md W31; R §9.1 item 27 |
| 76 | A manager whose launch failed | Stays stopped until `project start-again`, "pending" | The same, decided | permissions.md X10, X12; runtime.md §7 |
| 75 | Review rounds | "Counted and shown", how was open | Not counted. The review tasks and the commit each reviewed are the record | R §5.4 |
| 74 | Merges | `merge queue`, `merge turn`, `merge return` in the command line and the guides; the page showed the queue's order and "without a turn" | The three are not in the command line, its help or the built-in guides; what is built stays behind the local API; authorization unchanged; request, withdraw, done, failed stay; the briefs name no order and no turn; the page shows neither. The question of moving a request within the queue is gone | R §5.6, §7.1, §8, §9.1 item 12; permissions.md W19–W21, R9; runtime.md §6, §7, §11; code.md §4.3; chat.md §7 |
| 72, 73 | Dependencies | Unsaid in these files | A dependency before hand-written code, when it is needed, its licence and maintenance are fine and it does not notably add size or memory; reported by whoever adds it, judged by the manager | code.md §4.1, §5 row 17 |
| 72 | Ids | Three hand-written UUIDv7 generators | The `uuid` crate, one function. Ids made after a restart during a clock step-back can still sort before earlier ones; nothing rests on id order | data.md §3 |
| 79 | An idle worker with a task assigned and not started | No reminder, "pending" | Reminded in that task's thread, as for a task being done: «b 我觉得b逻辑上更简单». Two cases for a worker: it has a task; it has none | runtime.md §6; data.md §6.2 `reminder` |
| 80 | Close while starting. «启动中系统知道？ui上启动中不让按关闭不就行了» | A close ended the launch claim | A pending manager or teamlead start, or an agent still starting: Close is disabled and a close request gives the reason to wait until it starts. Nothing voids the pending start | R door 18, §9.1 item 25; inputs.md §2.4; data.md §6.2; permissions.md W29, T16, X11; code.md §2 |
| 81 | Supersede. «系统机制不变 底层是新的id 但是人类识别用的ixx的id保持一致 怎么样»; «任务编号本身系统id也是独立的吧，那新的intent里从头开始更好理解吧» | The new intent had its own display number | The successor has its own id, keeps the display number and starts task numbers at 1. One sidebar entry groups the abandoned earlier attempts under the present intent. A split has a new number | R §5.1, §7.2, §9.1 item 14; data.md §6; permissions.md W15–W16 |
| 82 | Change a blind reviewer. «这种情况task drop掉 然后新建task的流程是不是更简单？» | Reassignment was open | The task keeps its one worker. To change reviewers the teamlead drops it and makes a new review with its own worker and thread | R §5.4, §9.1 item 13a; permissions.md T6a, T8–T10; runtime.md §11 |

After review: the idle reminder tells the teamlead whether the blind review was delivered
or dropped. An approval for a blind worker goes to its review's thread even after delivery.
The teamlead guide assigns a blind review when it can start. Item 13a covers a failed
launch, close before delivery, drop, retry after a crash and both sides of the task–worker
link. Permissions §2 names the read of the task by id that supplies the thread root.

*Decision 83, the queue is the sidecar's.* «直接改成加队列吧 队列的实现用什么»; «等等 我的理解是这个队列是
sidecar用的 sidecar读取然后安排agent 所以读取到关闭 能瞬间关闭 理解一致吗»; «准确说是个订阅模型？sidecar订阅
主进程 ，然后自己内部queue？». Three reviews of the built `agents` module found the same class
of fault each time: something read in one unit and carried out in a later step, with another
path changing the agent between them.

| What | Before | Now | Where |
|---|---|---|---|
| What serializes work on one agent | "One step at a time per agent" in the daemon, a lock or a queue; a step took the agent's turn, read, called the runtime, recorded | The sidecar holds the one queue of its agent. The daemon has no step that spans two units | runtime.md §12.1 |
| How the daemon reaches a sidecar | A call that returns within a bound, three endings; `asked {action}` | A subscription: `owed` after each `hello`, `ask` for each new request, read from rows; nothing is waited for. `outcome` and `busy` as notices | runtime.md §2, §12.1, §12.8; inputs.md §1.3 |
| A close or a stop | Waited for the step under way; checked again before a prompt was written | Acted on when the sidecar reads it, also in the middle of a turn or of a prompt's write; after a close nothing is written. A prompt accepted before a close may be written if read before it; the close ends that turn | runtime.md §12.1, §12.5; inputs.md §2.4 |
| A busy agent | `busy`; the daemon retried at a turn's end, an idle, a reconnect, a deadline | `busy`, and the sidecar keeps the prompt and writes it when free; the daemon does not retry | runtime.md §12.5; permissions.md X8 |
| Who writes an agent's row | Any step, each checking that the row was still what it had read | What is asked (the claim, the fence): the asking unit. What is so: one writer in the daemon (a task per agent then; the daemon's one consumer since decision 85, below), from the sidecar's notices in order and from what it observes | runtime.md §12.1 item 4, §12.3; permissions.md X18; code.md §4.3, §5 rows 4, 5 |
| The row marked `working` when a prompt was decided | Written before the call, taken back if no turn started | Gone: only a notice writes `working` | runtime.md §12.1 |
| What a call left in doubt | Asked again at start, at connect, at a deadline per agent | Gone: a request with no outcome is owed and is published again at `hello`. The one deadline left is for observing a `lost` agent again | runtime.md §12.1, §12.2 |
| A command's answer | For a stop or close: the receipt as written; other paths waited for the agent's turn | Every command answers at once from its row | runtime.md §12.6 |
| The spawn | A runtime call with its own action states; a spawn that returned late | The claim row; the daemon starts the sidecar child; its first `hello` gets `owed`; the first report that the harness is up completes the launch, and a spawn error, `state stopped` or the present child's earlier exit fails it | runtime.md §12.1 item 5; permissions.md X11, X25 |
| Order across agents | The hand-over pass, with a step per agent | Acceptances commit in `ord` across agents, one unit each; two sidecars' writes are not ordered with each other | code.md §2; permissions.md X8 |
| A stop naming a turn that is not running | Decided by the daemon from its row | An older or dead generation: the daemon, at acceptance. Otherwise the sidecar says | runtime.md §12.6; inputs.md §2.4 |
| Restart | The daemon's | Both sides, one table | runtime.md §12.7 |
| N1's runtime interface and stand-in | Call and return; the stand-in answered calls | Publish requests, receive notices; the stand-in plays the sidecar with its queue; tests step both sides | runtime.md §12.8; R §9.1 |

The subscription review specifies close-first publication, withdrawal by a fresh `owed`, and reconnect after a notice could not be applied. A receipt stays `accepted` while confirmation is pending; harness death settles outstanding requests. N1 also checks order, claims and the manager's try (runtime.md §12; inputs.md §1.4; data.md §6.2).

*Decision 85, one dispatch out, one queue and one consumer in.* «我原来的image是主进程只有一个pub
所有的事件都进去（或者分topi），sidecar订阅 是自己的事件就进自己的queue处理 ，不是的就丢弃？»; «回来就是一反向的，
sidecar—》主进程的queue的意思？»; «两个方向在主进程里是2个queue还是1个». The user's sketch: in the main
process a box "event 分发" fed from outside with a line to each sidecar, each sidecar with
its own queue before its agent, and arrows back to a box "接收用 queue" that feeds "单一消费者".
The first build of one task per agent needed a table of tasks: two first events for one
agent each found none and installed one, so a generation was spawned twice; an agent made
later had no task unless someone named it; a task that panicked stranded its agent.

| What | Before | Now | Where |
|---|---|---|---|
| The way in | One tokio task per agent with its own bounded channel | One queue for the whole daemon and one consumer on a thread of its own: `hello`, notices, a connection's end, a child's exit, "rows changed", deadlines, a sweep's completion; one at a time, each in one unit | runtime.md §12.1 item 4, §12.8 (`Event`) |
| Who writes what is so, binds, publishes, spawns | The agent's task | The consumer alone, for every agent of the machine | runtime.md §12.1 items 4, 5, §12.2, §12.3; permissions.md X6, X18, X25; code.md §2, §4.3, §5 row 5 |
| The way out | "The agent's task publishes" | The dispatch: the consumer's step, no queue and no state; reads what is owed to one agent from rows and writes to that agent's connection only; never sent to all to discard. No list of recipients: the agent is on the request's row, the connection is the consumer's map | runtime.md §12.1 items 2, 4 |
| "Rows changed" | Given to each task; a new agent's task had to be made by someone | Names no agent, at most one in the queue; the consumer's pass reads the machine's agents from the rows, one unit each, so an agent made later is found | runtime.md §12.1 item 4 |
| A spawn made twice | Possible when two events installed two tasks | One consumer and its own memory: once per generation. A `starting` generation found at the consumer's start is observed first; one met later may spawn only if the consumer has spawned none for that generation in its life | runtime.md §12.1 items 4, 5 |
| A child that exits while its generation is not yet known dead | Unsaid; the build claimed a new generation at the deadline | The consumer keeps the exit and fails the launch when the generation is seen dead | runtime.md §12.1 item 5 |
| Order across agents | Unsaid between tasks; two hand-over passes could overlap and accept out of `ord` | The queue's order. Only the consumer walks the waiting inputs, so acceptances commit in the one walk's order | runtime.md §12.1 item 4; code.md §2; permissions.md X8 |
| What bounds one sidecar's flood | Its task's channel | A connection's share of the one queue | runtime.md §12.1 item 4 |
| What may not block | Unsaid | No handling waits for another process: `publish`, `spawn`, `observe`, `recorded` return at once; what waits is started and comes back as an event | runtime.md §12.1 item 4, §12.8 |
| A panic | The task was gone, its agent stranded | The consumer begins again as at the daemon's start: the queue and memory dropped, every connection hung up, rows read again | runtime.md §12.7 |
| Several daemons later | The task lives on the agent's machine's daemon | One queue and one consumer per daemon, for the agents of its machine | runtime.md §12.1 |
| N1's tests | Held each agent's pending events and chose the next agent | The test is the one queue: it chooses the next event and the consumer handles it; no variant drives tasks | runtime.md §12.8; R §9.1 |

After review: the pass settles receipts after close, bounds the input walk and retries missed work; a dead generation's close waits for its marker sweep's event. Runtime §12 specifies the spawn, observation, binding and panic rules; R §9.1 tests the real queue, and perf.md item 22 measures a close's publication under load.

Gone from the text: the task per agent, its `tokio::sync::mpsc` channel and "a task that
falls behind slows its own sidecar"; `agents::tell(agent, …)` naming the agent beside the
event; the sweep's separate "machine's handler". Unchanged: every user decision, and the
sidecar's side (its queue, a stop or a close acting when read, the action record).

Left to N2 by this: the frames and version; the event position and `events {after}`; the
bounds of a connection; how a hung sidecar holding its lock is resolved, including a
silent child before its first `hello` while a close is refused.

**Added after: N2's detailed design** ([sidecar.md](sidecar.md), new). It makes fixed what
runtime.md left to N2, changes no decision of the user, and adds to the N1 seam only
(fields, notice kinds, one publication). What it settles:

| What | Before (direction, or open) | Now | Where |
|---|---|---|---|
| A sidecar and its generation | "N2 says whether a sidecar can come back to a living harness" | One sidecar process per generation, never a second: the harness is on its pipes and dies with it. A dead sidecar is a dead generation | sidecar.md §1, §11 D1 |
| Starting a sidecar | Unsaid | `launch.json` in the instance directory (no secret), the two tokens and the marker in the environment, a session of its own; the harness gets the login-shell PATH behind the binary's own directory, `WORKRIVER_TOKEN`, the marker, and no `WORKRIVER_USER` | sidecar.md §2.2–2.4 |
| The data directory | "N2 takes the lock" | `<data>/lock`, held by the daemon while it runs | sidecar.md §2.1 |
| `dead` | "N2 says which observations count" | The instance lock is free and the process `harness.json` names is gone; observed again at a deadline | sidecar.md §2.6 |
| A launch that never says `hello`; a hung sidecar with its lock | Open; the row could stay `starting` for ever | A launch deadline at which the consumer ends the child it holds; the sidecar bounds its harness's start; with no child held, and for any hung sidecar, the user's sweep is the way to `dead` | sidecar.md §2.6, §2.7; runtime.md §12.2 |
| The harness died, the sidecar lives | "N2 sets the bound" | Outcomes, `stopped`, exit within 5 s | sidecar.md §2.8 |
| The frames | JSON-RPC, with reads that are answered | JSON-RPC notifications only, nothing answered; protocol version 1 and what a mismatch does; the bounds, each ending at most a binding | sidecar.md §3 |
| Reads for the page | `read`, `request` through the sidecar | The daemon reads the agent's file itself, read-only | sidecar.md §7 |
| The event position | "N2 adds it" | Every notice is a row of the file first and carries its `seq`; the sidecar sends a suffix in order from `events {after}`; the daemon keeps the applied position in a local table, written in the last unit a notice needs | sidecar.md §3.5; data.md §6.3 |
| The file | Two tables, sketched | `meta`, `event`, `action` with `generation`, `target`, `seq`; the event kinds; what is durable before what, and each crash point's receipt | sidecar.md §4 |
| A turn | Counted by the sidecar, unsaid how | A span of activity, so a request or its resolution after the harness's own turn end is inside a turn | sidecar.md §4.5 |
| The action id's text | In the code only | Written down, and kept in files | sidecar.md §3.4 |
| Codex | "A contract test of N2" | The mapping; one effect by the record alone (Codex does not deduplicate); the sidecar's own gate against joining a running turn, and what is reported if it joins; the three approval kinds; what history cannot say; no certain turn for a post | sidecar.md §5 |
| Close and sweep | Direction | The close's steps in one deadline; the session as the tie for an unreadable process; the process read and the leftovers; the sweep and the machine's record | sidecar.md §6 |
| A failed resume | "A new session whose first prompt is the mechanism guide and the brief" | The guide is the session's instructions; nothing is prompted that is not a row; a restarted agent is told by an ordinary message (open for the user) | sidecar.md §5.1, §9 |
| The present `runtime/acp/` | "Material" as a whole | Per file: carried, rewritten, or gone | sidecar.md §13 |

Open for the user after that first text: seven choices. The revision below replaces the
list.

**Added after: N2's design revised for its two reviews and two decisions of the user.**
The architecture review (1 P1, 10 P2, 11 P3) and the evidence check against the real
Codex 0.172.0 (1 P1, 2 P2, 1 P3), every finding applied; and the user's decisions 86 and
87. No other decision of the user is changed; the N1 seam gets additions only.

| What | Before | Now | Where |
|---|---|---|---|
| **Decision 86** (replaces 80): a close while the agent is starting | Refused (`agent_starting`), Close disabled | Accepted, waits as a row, is the fence; the sidecar finds it first in what is owed and closes at once; a sidecar that never connects: settled when the launch deadline fails the launch. The code `agent_starting` is gone | inputs.md §1.2, §2.4; permissions.md W29, T16; runtime.md §7, §12.2, §12.6; sidecar.md §2.7; R §3.3 door 18, §3.4, §8, §9.1 item 25 |
| **Decision 87**: time limits | Four limits, open | Events first. One launch deadline up to the harness being up (the sidecar's own limit on the harness's start is gone); a short forced end at a close (5 s in all); no limit for a prompt or a stop written and not confirmed (settled by the confirmation, an error, the turn's end, a death or the user's close; the page shows for how long. "The user's stop" was in this list until decision 137: a stop settles no prompt). The other times are first-version values, each replaced by an event where one exists | sidecar.md §2.4, §2.7, §4.4, §6.1, §14.5; R §3.4 |
| What a new generation is sent (review P1-1) | "Everything above the position", and a new generation's position is 0 while the file spans generations | A sidecar sends only its own generation's rows | sidecar.md §3.5, D9; data.md §6.3 |
| What an older binary does with what it does not know (P2-1) | Fields and methods only | A table for both sides: an unknown request ends "not written: not supported"; an unknown notice with a `seq` moves the position | sidecar.md §3.2, D10 |
| A sidecar refused for its version (P2-2) | Closes itself; the other ways an open choice | The refusal says what to do (`then`: `close`, `after_turn`, `stay`; `close` when absent); a version-1 sidecar does all three. The choice stays open without being a one-way door | sidecar.md §3.2, §3.4, D10, OPEN 4 |
| Names (P2-3) | "Variable and file names" two-way as a whole | Listed one by one; one-way wherever two versions meet | sidecar.md §11, D2, D11 |
| The instance lock (P2-4, P3-7) | Tried once | Retried for 2 s; `observe` answers `NotKnown` without looking while the runtime has a spawn under way or holds the child | sidecar.md §2.2, §2.3, §2.6 |
| Waiting for quota across a reconnect (P2-5) | Lost: `hello` could not say it | `hello.quota`; the sidecar holds prompts meanwhile; `quota` is reported before the turn's end | sidecar.md §3.3, §4.4, §8.2; runtime.md §12.3 S1 |
| A close that cannot be immediate (P2-6) | "One case" | Two, each with what the page shows and the way out; `harness.json` is written before the harness is started | sidecar.md §2.4, §2.6 |
| A server request the adapter does not know (P2-7) | An event and a notice; the turn hangs | Refused at once with an error, and a notice | sidecar.md §5.5 |
| The sidecar's core (P2-9) | Unsaid | A function of one input, so N1's invariants test can step the real one | sidecar.md §4.4, §14.1 |
| Observing an unbound agent again | A deadline, 1 s to 60 s | An event: the child's exit, or the instance lock coming free | sidecar.md §2.6 |
| The position's edges (P3-2) | Unsaid | A refused notice moves it; a unit that fails every time is shown; a file that was replaced is shown | sidecar.md §3.5 |
| A dead generation's waiting delivery and stop (P3-3) | Unsaid | By the rules that stand; the suffix is not read | sidecar.md §4.2 |
| Durability (P3-4), the port (P3-5), a `starting` row after a restart (P3-6) | Unsaid | The limit on macOS; the port is not changed while agents run; the launch deadline is set again | sidecar.md §4.1, §2.2, §2.7 |
| A stop; an option's text (P3-9) | "Interrupt if a harness turn runs"; labels made by the adapter | The adapter ends what is under way in the span; a known option travels as its id and the page writes its text. A list of what N3 must answer | sidecar.md §3.3, §4.5, §5.2, §10 |
| A turn (follows from decision 87) | Began at the harness's word | Begins at the sidecar's write of a prompt: the agent is busy from then. Whether the turn can be stopped yet is a separate statement of the sidecar (decision 137) | sidecar.md §4.5 |
| **What proves an approval answer** (evidence P1) | `serverRequest/resolved` before the turn's end | That order proves nothing (measured). Proof is an effect matched to the request: the item in the state only that answer gives, or the turn going on uninterrupted after the resolution. An interrupted turn leaves the answer "cannot be confirmed". No 5 s rule: a request ends at its `resolved` | sidecar.md §5.5 |
| The guide on a resumed thread (evidence P2-1) | Developer instructions on both calls | Delivered only at a start (measured; since M24 on both, a resume's for after a compaction); for a resumed thread with another guide, the head of the first prompt written | sidecar.md §5.1 |
| The quota is back (evidence P2-2) | The windows no longer used up | Only `ordinaryUsageAllowed: true` from a read; the reset time schedules the read | sidecar.md §8.2 |
| Token usage (evidence P3-1) | "With the turn's end" | From `thread/tokenUsage/updated` | sidecar.md §5.4 |
| The slices (P3-10) | | N2.5 and N2.6 after N2.4; N2.1 has a test daemon endpoint; `setsid` and a double fork are N2.3's; N2.0's list is what the evidence check left | sidecar.md §14.1 |

Open for the user now (sidecar.md §14.4, in the order to ask): running agents at an
upgrade that changes the protocol (4); who ends a process that stands in the way (3);
`ask` and `auto` for Codex (5); leaving `waiting_quota` (6); the message to a restarted
agent (7); same-session processes at a close whose environment cannot be read (8);
processes of the previous generation at a recovery (9); after the user's sweep of an
agent that does not answer (10). None holds up N2.1.

**For the code already built in N1**: decision 86 takes out the refusal `agent_starting`
and the disabled Close.

# Revision 3.3

One thing: the user's decision 56. **The manager only coordinates; the team merges.** "The
manager merges" was never the user's decision; it was the manager's own addition and is
withdrawn, with the sentence of decision 54 that the manager fetches and merges at the fixed
place.

| What moved | From | To | Where |
|---|---|---|---|
| Doing the merge (fetch, merge, push) | The manager, on the page machine | The teamlead, or a worker it gives the job, on the team's own machine | R §1, §5.6, §7.1; runtime.md §7 (the briefs) |
| The result of a merge: the resulting commit and how, or that it failed and why | Columns of `merge`, in P, written by the manager | A new row, `merge_result`, in the team's machine's stream, written by the teamlead | data.md §2, §6.2; permissions.md T13a |
| `merge` in P | The manager's handling and its outcome: `queued` / `merged` / `returned` | The manager's coordination only: `queued` / `turn` / `returned`, the candidate it saw, a note | data.md §2, §6.1 |
| The commands | `merge queue`, `merge done`, `merge return` for the manager | The manager: `merge queue`, `merge turn`, `merge return`. The teamlead: `merge request`, `merge withdraw`, `merge done`, `merge failed` | runtime.md §11; permissions.md W19–W21, T12–T13a |
| The notices, each one message with one recipient | A result, to the teamlead | A request and a result, to the manager; a turn and a sending back, to the teamlead | chat.md §7 |
| A manager's place and what it reads | The project's code place on the page machine; code diffs | An empty directory; no code diff (R17 refuses a manager) | data.md §6.1; runtime.md §7; permissions.md R17 |
| A manager's brief | "Where the project's code is" and merge handling | The project's merge queue, who has the turn, each result; no code place | runtime.md §7 |
| A teamlead's brief | — | Its merge requests: queued, its turn (then it merges), sent back and why | runtime.md §7 |
| A project with a local path | Could be delegated and merged only while its machine was the page machine; an open question; a "pending" mark on W12; a condition in X12 | Delegated only to a team on that machine; the page machine does not matter. The question, the mark and the condition are gone | data.md §6.1; permissions.md W12, X12; R §10.6, §11, §12 |
| `team finish` | Five conditions | A sixth: every merge request of the intent has a result or is withdrawn | R §5.2, §11 item 1a |
| `intent done` | Did not depend on a merge | Still does not; said so | R §5.6 |
| N1's acceptance | "`merge done` takes a made-up commit" by the manager | Item 12: who writes what, the path, the refusals, and what is recorded without being refused | R §9.1 |
| The one-way doors | — | Door 35: who writes what of a merge | R §3.3 |

Unchanged: the request stays tied to an exact candidate commit; a line's close and its
handoff come before a request; the product enforces no workflow (how many have the turn,
whether the user is asked, whether CI is awaited); two teams pushing at once is git's to
refuse.

# Revision 3.2

Two things: the eleven smallest fixes of the verification of revision 3.1 (all accepted),
with its permission audit and its notes on the case cells; and the user's decision 54.

## 1. The eleven fixes

| # | The fix | What changed | Where |
|---|---|---|---|
| 1 | A stopped switch keeps existing receipts and identifies the old target | The stopped page machine gives one final watermark for its project stream (whole if its packets are gone) **and its own stream**. A clean stop drains the managers; a killed one may leave receipts `accepted`. Every existing receipt is kept; only outstanding rows go on, by the ordinary rules. A message to the old manager by name is never given to the new one; "closed" is said from the old machine's own stream | sync.md §5.1; inputs.md §4.10; permissions.md P6 |
| 2 | An ended request is not proof the answer had no effect | Three facts stored apart: `not_issued` (definitely); `unconfirmed` + `request_ended` (possibly issued, the request ended; the row claims nothing); `no_echo` / `agent_gone`. A possibly issued answer is issued again only when the earlier write cannot have a second effect. Evidence is matched by action id, or by being the only action issued for that exact target; a stop is `stopped` only so. A final uncertain receipt may be promoted to `confirmed`, and X7 allows exactly that. A vanished input: `input_lost`, no dispatch, **no lookup** | inputs.md §1.2, §1.3, §1.4, §2.3; runtime.md §2; permissions.md §7.1, X6, X7 |
| 3 | A close invalidates a launch under way (replaced by decision 80 above); a restart is ordered after the close | An accepted close sets a row that is still `starting` to `closed`, so the launch's completion fails; the close's receipt is `confirmed` only after the spawned process is accounted for; the tuple is checked again at dispatch and record. `closed_try` records the start counter at the close; only a newer start request by the user clears a human fence. A manager's fence is also in P (`project.manager_closed_try`), so it survives a switch; X12 honours it. A stop of the page service closes managers as `workriver`, not as the user | inputs.md §2.4; data.md §6.1, §6.2; permissions.md X1, X11, X12, X24 |
| 4 | The remembered higher page machine governs start-up and the release of effects | `workriver serve` first compares what is applied with what is remembered (number and machine); a mismatch means "does not serve", after a restart and after a failed replacement too. The gate is bound to the present authenticated session and its last reported head, cleared on an error or a change of identity; settlement is a transaction of its own, then acceptance. A message written in P passes the same gate whichever reaction hands it over; only what depends on P waits during a backlog | sync.md §5.1, §5.2; inputs.md §1.6; code.md §2; data.md §6.3; permissions.md X5, X8, X20 |
| 5 | The whole content and equal numbers at the authority boundary | A disagreement is never a reason to send, or to accept, an ordinary whole content: the same `seq` with another `id` is refused, except the user's repair and P from a higher page machine. What a peer announces and what is applied must agree, or the apply rolls back. A third machine that sees two holders of one number refuses both. `--keep` is allowed only on a machine that saw the dispute; it takes the next number with `how = keep`. A machine's own stream is never rewritten. One operator is assumed for a switch | sync.md §1, §3, §4, §5; data.md §5.3, §5.4, §6.1; permissions.md L4, P3, P4, X15, X21 |
| 6 | Complete the default-deny inventory | See section 2 below | permissions.md |
| 7 | The third delivery result is evidence-based; implicit replies are routed safely | `not_answered` only when the sidecar states it saw that turn's posts completely; otherwise `ended`, which may later become `answered` and never `not_answered`. Evidence is matched to the receipt's action, agent and generation. A post with no place is accepted only when the daemon knows the delivery for certain; else the agent names the place | chat.md §3.2; runtime.md §2, §11; permissions.md W23, T18 |
| 8 | Physical key isolation agrees with the schema | `counter` is keyed by (`name`, `owner`). `owner` is compared as exact text, binary collation, in every key and unique index; the store's check at open includes it. The check runs on the captured changeset before commit at a local write, and before any change at an apply; an incoming changeset that declares another key is refused | data.md §1, §4 item 8, §5.2, §6.1 |
| 9 | Cursors are qualified; ties and absence are defined across the three orders | A read and a mark-read carry the page machine, number **and** machine, with the channel and root. A stored read position is valid in the copy of P it is in; nothing is remapped. Hand-over order: P's messages by `ord`; then within a channel by `pos`; between channels by `created_at`, then `id`. No candidate waits for publication | chat.md §3, §3.3, §4; R §9.1 items 18, 19 |
| 10 | Terminal-team gaps closed without losing late approvals | `agent resume` requires a working team, like every spawn. What still goes through after `finished` or `stopped` is listed, and nothing else does. A request from a turn that was running when the team ended is opened and answered and blocks `intent done`; the teamlead closes only when idle with nothing pending. A notice of a new request for a closed generation is dropped. The handoff stays in the intent's channel | R §5.2; inputs.md §2.3, §2.4; permissions.md T17, S3, X3 |
| 11 | Rebase is tested without a forbidden migration | N1's migration test: the positive case uses a row-local conversion, with stale copies, rows written while away, and a re-base through the page machine; it asserts the refusals by named decision points. The cross-stream backfill is a negative control, labelled | R §9.1 item 6; data.md §5.4 |

Where two fixes interact, R §11 items 2 to 5 and 8 say how they were reconciled.

## 2. The permission audit (fix 6)

| The audit's surface | Rows added or narrowed |
|---|---|
| Local user entry | A new section 4: L1 `machine route`; L2–L4 `workriver serve`, `--emergency`, `--keep`, each with its allowed state; L5 local harness commands. W35 and X21: repair. Signing in is declared an authentication-layer exception (rule 10) |
| Harnesses | W33 / P9 / X13 detection; W34 / P10 / X22 the behaviour test and its result. The site probe is gone with decision 54 |
| Aliases and compound writes | Rule 9 maps `chat read`, `task show/list`, `agent status/read/list` to their R rows. `agent start --task` is dropped (T14). T8, T9: the teamlead's scope is written out. W19 is split into W19 queue, W20 record, W21 return, each with its state |
| Read projections | R18 grants exactly the predecessor's handoff message and the dependency delivery notes. R8 says what a blind worker's task read returns and that foreign references are ids only. P7, P8, P11 name the object and the condition at the answering machine |
| Sidecar notices | 7.1: a notice needs the bound connection, the present generation and an agent that is not closed; each notice names the reaction that writes for it (X18, X19, X7, X8, X16); the tokens' end is X18 |
| Peer calls | P0 ping; P3 / P4 split (P; another machine's stream, never the answerer's own); P5 scoped; P6 the stopped-source exception, not a general right; P7–P12 with state |
| Reactions | X17 a gate made to wait and the dropped-predecessor projection; X11 completes or fails a launch and sets `team.working` / `failed`; X12 the managers' start, stop and the close policy; X23 a teamlead's local stop or close with its own durable receipt (`order_receipt.origin = local`); X20 remembering a higher page machine; X21 repair; X5 and X8 tell P-origin from machine-origin; X9 names who writes a record's message and X4 how the other stream's order row is keyed |

## 3. The case cells (the verification's section 4)

Sections 4.6 and 4.11 of inputs.md are now two full tables each (one per branch), every cell
with receipt, page, system and user. Tightened as asked: 4.1 (which operations leave a
message; a failed close is an outcome, not a closure); 4.2 (the sweep's re-check; `stopped`
on matched evidence); 4.4 and 4.5 (`already_answered` against `request_ended`; an empty
result on refusal; the ordinary result of a close for a live matching generation); 4.6
("taken up", not "handed"; no effect on the winning branch); 4.7 to 4.9 (the retry branch
named by the harness's capability; `not_issued` against `request_ended`; a recorded outcome
kept before anything is inferred; an accepted delivery never moves to another agent); 4.10
(existing receipts stand); 4.11 (no lookup; the request is whatever the sidecar says);
4.12 (one answer effect, not one issue; no new target, not one signal); 4.13 (the page
machine, not a number; a stop and a close of one generation each with its own outcome).

## 4. Decision 54: no sites

| Removed | Replaced by |
|---|---|
| The `site` table, registering "machine:directory", `site add / edit / remove` | A project records one code source: `source_kind`, `source`, `source_machine?` (data.md §6.1) |
| `intent.site_id`, `team.site_id` | `intent.machine_id`: a delegation names a machine |
| The check that a directory exists and is a checkout; revision 3.1's open question 1 | Nothing. No directory is registered or checked |
| The per-site approval mode | `project.approvals`, and `project_machine.approvals` per machine when set |
| "A project with no directory on the page machine cannot be merged" | For a remote URL: the fixed place `<data>/repos/<project id>/` on every machine, where the teamlead and the manager run git themselves. For a local path: that repository, on that machine only (R §11.1, §12.1) |
| The permission rows of a site (W6, W7, the probe in P8) and R3's sites | W1, W3, W4 (the code source and the approval modes); W12 names a machine |
| N1's site cases | R §9.1 item 8: a delegation to a machine; a local path to its own machine only; the brief names the place and `.local/`; which approval mode an agent starts with |
| — | The convention `<data>/repos/<project id>/.local/` for files that are not in git. No mechanism; those files are not solved in this version (R §10.7) |

Touched for it: data.md §2, §6.1, §6.2; runtime.md §7, §9, §11; sync.md §7; code.md §2, §4;
permissions.md §3, §6; README §1, §2, §3.3, §5.1, §7.1, §8, §9.1, §10.

# Revision 3.1

Round 3 said N1 may not start, with eleven blocking one-way findings. The user settled them
by a prototype (branch `spike/n1-proto`, commit 7d7217c, 118 tests) and this correction.
Test names are the prototype's; `findings.rs` unless a file is given. They are evidence for
a rule, not N1's tests: N1's own are R §9.1.

## 1. The eleven blockers

| Blocker | The rule that closes it | Where | Prototype test that showed it | Decision 53 |
|---|---|---|---|---|
| **P1-1** deliveries have several writers | A delivery is handled and receipted by the side its recipient lives on: the manager's in P, a teamlead's or worker's in its machine's stream; the user has none. A message has one recipient with its side fixed when written; only a delivery from that side is read; a void is all or nothing | data.md §2; chat.md §2, §3.2; inputs.md §1.1, §1.5 | `p1_1_one_message_two_sides_each_side_writes_its_own_delivery`, `p1_1_the_two_directions_are_the_same_mechanism`, `p1_1_emergency_the_old_receipt_is_in_the_voided_tail_and_nothing_collides` | **Made the handover half unnecessary**: no cut during a running handover, so no rule for a delivery accepted but not issued at it. What remains is the general rule for a delivery whose agent is not there (inputs.md 4.10) |
| **P1-2** an action id does not prove an effect | The sidecar keeps `accepted`, `possibly_issued` (before the write), `done`. A possibly issued id is issued again only when the harness deduplicates, the effect is idempotent on its exact target, or the target still waits. One answer in flight per request. Evidence from the target overrides the receipt. Final reasons instead of a silent state; Resend only for final eligible deliveries, checked in the transaction | inputs.md §1.3, §1.4, §2.3; runtime.md §2 | `p1_2_a_kill_of_the_daemon_at_each_boundary_one_receipt_one_effect`, `p1_2_a_sidecar_fault_at_each_point_never_a_second_effect`, `p1_2_control_issuing_a_possibly_issued_prompt_again_is_a_second_execution`, `p1_2_evidence_from_the_target_confirms_what_the_reply_lost`, `p1_2_control_without_serialization_two_answers_are_in_flight_for_one_request` | Not affected. (The review's "reconcile receipts after an emergency" is reduced to one lookup, R §11.5) |
| **P1-3** target of close and sweep | A stop and a close name the generation; a close for a newer one is refused (`agent_restarted`); a sweep carries its captured, non-empty list; there is no "all". An accepted close is a fence: recovery leaves the agent alone, under this revision a launch under way lost (replaced by decision 80), the check is repeated at dispatch and at record. What the user closed only the user starts again | inputs.md §2.4; data.md §3, §6.2 (`closed_by`, `closed_generation`, the `starting` row as the claim) | `p1_3_an_input_must_name_its_exact_target`, `p1_3_a_close_for_a_generation_does_not_close_the_next_one`, `p1_3_an_accepted_close_wins_over_recovery_until_the_user_starts_it_again`, `p1_3_a_sweep_run_again_after_a_crash_touches_only_what_was_named`. The launch that returns after a close is **beyond the prototype** (its review's probe failed); item 25 now tests the refusal under decision 80 | Not affected |
| **P1-4** no shared release gate | One predicate, "project state is current": the connection from the highest-numbered page machine is open, P's apply is not stopped, this copy of P is based and not waiting to be replaced, and P's progress equals the head reported **last**; on the page machine: it is serving and its number is the highest seen. It holds back accepting an input and starting a team from a delegation, nothing else. Settled means the team's row is `stopped`. An intent gone from P stops its team | inputs.md §1.6; code.md §2; sync.md §3 | `p1_4_after_a_restart_no_input_is_taken_and_no_team_started_from_an_old_delegation`, `p1_4_a_failed_apply_closes_the_gate_while_the_connection_stays_up`, `p1_4_control_the_literal_gate_hands_a_message_into_an_abandoned_intent`, `p1_4_an_intent_that_is_gone_after_p_was_replaced_stops_its_team` | **Made part unnecessary**: no rule for what an old page machine may still accept while it hands over. A page machine that sees a higher number simply stops serving |
| **P1-5** pruning removes the proof | No proof is carried. A number goes up each time a machine takes the role; a machine accepts project data only from the highest number it has seen; a lower one stops serving and takes P whole; equal ones stop and ask the user. A retry below the retained floor is passed over; a whole content below the receiver's progress is refused, except P from a higher number | sync.md §5; data.md §5.3, §5.4, §6.1 (`hub.n`), §6.3 (`seen_hub_n`) | sync.rs `emergency_activation_voids_the_tail_and_the_old_page_machine_returns`, `two_emergency_activations_are_two_lineages`; store.rs `a_retry_below_the_retained_floor_is_passed_over_and_changes_nothing`, `a_stale_whole_content_and_ones_own_stream_are_refused` | **Replaced most of it.** The prototype's chain of `hub` rows with `(prev_seq, prev_id)` and its four-case comparison, and the review's set-aside state and equal-height checks, are not needed: one number does it. N1 tests the number (R §9.1 items 28–30), not the prototype's lineage |
| **P1-6** the permission surface | A complete inventory: every command and route, read, sidecar notice, peer call and reaction with its action, canonical target, who may, scope and state. Default deny for everyone. Resolve, then authorize, inside the operation's transaction. A credential serves one purpose | permissions.md (new); R §6 | The prototype only stubbed it: `p1_6_reads_the_flows_need_and_ids_that_carry_no_right`, `p1_6_the_service_actions_have_their_own_principals`. The inventory is this correction's; every row is a test case of N1 (R §9.1 item 31) | Removed the handover rows; added P5 (pull P from a stopped page machine) |
| **P1-7** chat's interface lacks inputs | `post` is given the recipient, its side and the author's turn or none; `accept` takes no turn and asks the scope again; `confirm` binds the turn the runtime returned; an agent holds at most one undelivered blind review; a thread is a message's optional root; a post's turn is recorded only when certain, and `answered` / `not_answered` are claimed only from it | chat.md §1–5 | `p1_7_one_undelivered_blind_review_per_agent_is_its_whole_scope`, `p1_7_the_scope_is_asked_again_when_the_delivery_is_accepted`, `p1_7_a_delivery_is_accepted_without_a_turn_and_bound_to_the_one_the_runtime_returns`. The prototype's "the turn the daemon knows" was **shown wrong** by its review's probe; the rule here is the conservative one | Not affected |
| **P2-1** the validator | The real table is checked against the registry before any change; a whole content is inserts only and checked before the delete; every key and unique index is `id` or contains `owner`; no foreign key, no trigger; the store refuses to open a database that breaks this; the key flag is a place, an update's owner is read from the table | data.md §1, §4 item 8, §5.2, §5.4 | store.rs `a_missing_or_narrower_physical_table_is_refused_not_skipped`, `whole_content_is_validated_before_anything_is_deleted`, `an_empty_whole_content_is_valid_and_empties_the_copy`, `an_unscoped_unique_couples_two_writers_and_the_lint_finds_it`. The check **at open** is beyond the prototype (its review reopened a broken database) | Not affected |
| **P2-2** the orders | Three orders, each its own: acceptance by `ord`, hand-over per agent, publication by `pos`. `ord` is a counter row of P. A read and a mark-read carry the page machine number. An order row whose message is gone is neither shown nor counted | chat.md §3; inputs.md §1.1, §1.6; data.md §6.1 | `p2_2_inputs_of_the_four_kinds_are_taken_up_in_the_order_written`, `p2_2_the_counter_is_a_row_of_the_project_stream_and_goes_with_it`, `p2_2_a_recipient_elsewhere_is_served_before_the_orderer_placed_the_message` | **Simplified it**: the review's lineage-qualified cursor is one integer, the page machine number |
| **P2-3** `finished` as an end state | Every operation that adds work or agents checks `team.state = working` in its transaction; a launch writes its row first; `intent done` needs the finished team, its handoff message and order row in the intent's channel, every agent closed, no approval pending, on a based copy | R §5.1, §5.2; permissions.md §4 | `p2_3_the_mechanism_refusals_of_team_finish`, `p2_3_finish_and_a_launch_cannot_pass_each_other`, `p2_3_control_without_the_fence_a_finished_team_gets_a_live_worker`, `p2_3_intent_done_needs_the_handoff_in_the_channel_and_a_quiet_team` | Not affected |
| **P2-4** migration across stale copies | After a migration every stream is sent whole once, each beginning at its writer; a copy not yet based takes no increment, is not forwarded, and is not used by an action that must be sure; a migration converts each row from itself alone | data.md §5.5; sync.md §6 | sync.rs `upgrade_as_designed_copies_in_step_stay_different_for_ever`, `upgrade_every_stream_is_sent_whole_once_from_its_writer`, `upgrade_rows_written_while_away_are_converted_and_arrive` | Not affected |

Round 3's two-way findings, where this correction touched them: P2-5 (N1's items now name
their entry point and count effects, R §9.1); P2-6 (what a task shows of its model,
data.md §6.2; the site check is open question 1); P3-1 (decision 42 is the scope; the
question is gone); P3-2 (one vocabulary of five states, inputs.md §1.2; `passed_version`
kept apart from the latest outcome); P3-3 (`packet.actor` dropped; the watermark's time kept
in `stream_progress`; the key prose fixed in data.md §6).

## 2. The user's decisions 43–53

| # | Decision (short) | Where it landed |
|---|---|---|
| 43 | No per-intent range of worker models; `agent start` refuses only a harness the machine lacks and lists what it has; the harness's own error for a model is returned | data.md §6.1 (the field is gone); runtime.md §9; permissions.md T14 (no range row); R §9.1 item 13. Revision 3's open question 1 is gone |
| 44 | The daemon detects harnesses at every start, writes them as its machine's rows; "detect again"; a failed start updates the row; no polling; a model list for reference only. **Superseded on 2026-12-13 by the user's own design**: no detection or registration at a start; the user adds harnesses on a machine's page and nothing is recorded until the user confirms. On 2026-12-17 the user specified that only a person removes a harness. A failed start leaves its row alone | data.md §6.2 (`machine_harness`); runtime.md §9; permissions.md W33, W33a, X13 |
| 45–46 | One @ mechanism, two sides; each recipient's delivery receipted by its side; the user has no delivery row; every notice is one message with an @; @manager allowed in an intent channel | data.md §2; chat.md §2, §3.2, §7; R §5.2 (the handoff is in the intent's channel) |
| 47 | Not in the task | R §11.1, §12.3 |
| 48 | At most one @ recipient per message; one delivery state; a void all or nothing; the case table 56 → 52 | chat.md §2, §8; inputs.md §1.5, §4 |
| 49 | Slack's threads: any message may have one; a task's thread is under its announcing message; an agent answers in the same thread by default; the blind range is still its task's thread | chat.md §1, §3.2, §5, §6; data.md §6.2 (`task.thread_root`) |
| 50 | What the user closed stays closed until the user starts it again; a close names the generation; the manager may not restart it; the intent shows it; workers go on | inputs.md §2.4; data.md §6.2; permissions.md W13, X1, X10; R §5.2 |
| 51 | Emergency activation for the page machine only, simple: void, no compensation; state the two known costs | sync.md §5.3; inputs.md §4.11; R §10.7 |
| 52 | **Superseded by the delivery redesign of 2026-12-06 to 2026-12-09** (six states, seven words: [delivery.md](delivery.md) section 4, inputs.md §1.2), which the user decided item by item (recorded 2026-12-13). It was: the page shows five states; "did not take effect" covers a refusal and "accepted, then the target went away", told apart by fixed reason codes; an approval answer whose agent restarted reads "did not take effect: the agent restarted and the request ended with it" | inputs.md §1.2 |
| 53 | The page machine changes only by the user running `workriver serve`, in two cases; three rules of a number; no transfer while the previous one runs; the removals | sync.md §5; data.md §6.1, §6.3; inputs.md §4.10, §4.11; R §3.3 |

## 3. What the correction did not touch

The direction-only parts (runtime.md sections 1, 3, 5–8, 10; sync.md sections 1, 2, 4, 7;
perf.md; R §8) stand as in revision 3, except where a decision above removed something from
them (handover, the model range) or a blocker's rule had to be stated there (the action
record in runtime.md §2).

# Revision 3

### What changed in kind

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

### The user's decisions 25–41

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
| 33 | An @ never interrupts a running turn; "not delivered: busy"; the same between agents | As decided. **Superseded by decision 116 (revision 3.5)**: the manager proposed it on 2026-11-30 and the user agreed («可以»); the user reversed it on 2026-12-02 («那就打断啊 当时为什么有这个rule？»; «以后设计整个这个规则都不要。 现在按照(一) 只针对刚才那个窄缝。做»). What stands is a condition, not a principle. (An earlier wording here said "the user never said this": wrong) | chat.md §3.2; inputs.md §4.2; delivery.md §8 |
| 34 | `react-virtuoso` approved, only it; measure a 10,000-message channel first | As decided | chat.md §9; R §9.2 N4 |
| 35 | Emergency activation voids the whole unsynced tail; what synced stays; outside facts are not undone; the confirmation shows the watermark | As decided; receipts whose input is gone are listed | sync.md §5.2, §5.3; inputs.md §4.11 |
| 36 | Only the teamlead decides findings; chores removed; no "mark as to-do" | As decided. The manager's own `todo` list stays; it is not a user's to-do | R §5.5, §11.9; data.md §6 |
| 37 | The behaviour test is triggered from the machine page, never blocks; the page shows the executable, its version, the last passing version, "not tested" or the failure | Columns on `machine_harness`; the page | data.md §6.2; runtime.md §8; R §8 |
| 38 | Progress and result are two columns; "cannot be confirmed" is reconciled by the system; every action has its id; one case left to the user, with Resend | As decided. One wrinkle: an approval answer whose agent died ends as "not accepted: the target is gone" | inputs.md §1.2–1.4; R §11.2 |
| 39 | A complete case table: four kinds × fourteen situations, each cell an acceptance case | Written out in full, no "see elsewhere" | inputs.md §4; R §9.1 item 16 |
| 40 | Reverses "keep every changeset": two ways to send in one format; packets deleted once everyone has them; a limit for offline machines; schema not restricted; the three-step upgrade; inputs processed because they have no result; of P1-2 only the shape check stays; no history page | As decided. Table shapes fixed now; the exchange is direction | data.md §5; sync.md §3, §4, §6; inputs.md §1.6 |
| 41 | Performance: partial refresh on the "someone else's message" tier; "many changes at once" is a condition, not a number; switching to a large intent stays 200/500 ms, its graph's first layout 1 s / 1.5 s with a placeholder | As decided | perf.md §2 |

### Round 2's findings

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
