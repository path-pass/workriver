# next: the task panel in the middle, the right column for conversation only, and the kinds of task in a file

A design, not yet approved by the user. When it is built its rules go into
[page.md](page.md) and [chat.md](chat.md) (section 7 has the text) and this file is removed.
To look at: [page-mock/task-panel.html](page-mock/task-panel.html) (four screens, light and dark).

**What changes is what the page draws.** What is recorded, sent and delivered, the agents'
commands, the tables and the permissions stay. The API gains the fields of section 4.
Section 8, the kinds of task, is the one part that also changes a table and a command.

Marks: **USER** the user's own words cover it; **PROPOSED** this file's choice, for the user
to accept or change.

## 1. The user's words (2026-12-26)

1. «现行版本的中间栏的详细都应该保留 包括task的输入输出 gate的输入 review的输入»
2. «反过来右侧边栏塞了什么不应该塞得东西进去了？ 右侧边栏的意图是agent和agent，agent和人对话的地方，现在把task硬塞进去了？»
3. Templates come **after the cutover**, not never: «没有模版是因为现在有模板也会大量废弃节点，应该标注成main切换之后做吧»
   (an earlier «这个我确认过，现在的版本不需要» is about the version now). Findings decided by the teamlead: «这个是对的».
   Asking the agent that did the task: «这个被右侧的对话的metion取代了».

An earlier answer this moves: the delivery note is shown whole by default (2026-12-13, «a»),
asked about the thread. The note stays whole and unfolded; its place becomes the panel.

## 2. The panel

### 2.1 Where, and how it opens

- **USER**: in the middle column, under the flow, for the picked task. Input and Output side
  by side, as the present version has them.
- **PROPOSED**, all below:
- With a task picked the flow view splits: the graph above, the panel below. The bar between
  them is dragged (and moved with the arrow keys), and its place is remembered per browser.
  The panel starts at 55 % of what is under the line key; the graph keeps at least 120 px and
  the panel 200 px. Each scrolls by itself, the panel's head staying. With nothing picked the
  graph has all the height. (The present page scrolls as a whole; the new middle does not.)
- After the split the picked node is brought into view if it is not (`Center`, which must also
  run when the graph's height changes, not only when the node does).
- **A click on a node, or on a task's chip, opens the panel in the middle and the task's
  thread on the right**, which replaces the channel as decision 128 says («替换»). The address
  is today's `?task=`.
- **An address with a task shows the flow**, also when the remembered view is code or agents
  (`intentView`: `view ?? (task ? 'flow' : kept)`). Page.md 3.3 says so already; today the
  kept view wins, and the panel would not be seen. The remembered view does not change.
- **Leaving the thread keeps the panel**: "← i14 channel" and the conversation / needs-you
  tabs change the right column only. The address gains `right=channel` (the task stays
  picked, the channel is on the right). Closing the panel (✕) unpicks the task and brings the
  channel back.
- **Esc does one thing a press**, outside a field and with no dialog open: the thread, then
  the panel, then the picked line. Today the thread's and the line key's listeners both act on
  one press; they become one handler.
- Picking code or agents unpicks the task, as today.
- Width: Input and Output are side by side while the panel is 560 px or wider (a container
  query), else Output goes under Input. Below 960 px (one column at a time) a node's click
  stays in "work" and the panel takes the graph's place, with "← flow"; the thread waits in
  "conversation". Today that click switches to "conversation".

### 2.2 The head

One line: the agent's mark, `i14#9`, the title, the kind, the agent's name, the state in its
colour (and "blind"). At its right: copy the task's link, ✕. The picked mark is ink, so the
head is not violet as today's panel is (page.md section 2: violet marks where the user acts).

A second line of facts: harness and model started with, and what it reported it ran (or "not
reported"); the line's **branch** (from the intent read; today's thread head prints the line's
id); the tasks it comes after, as chips.

While the agent is `blocked` (the flow's own agents read): one line under them, "worker-b is
waiting for you", which opens the thread, where the request's card is. The present panel's
line, without the terminal.

### 2.3 Input and Output by kind

| Kind | Input | Output |
|---|---|---|
| Implement, research | `text`, cut at the present height with "show more". Each `note`: who, when, text, under the text and never merged into it, oldest first. The finding that caused it: its review's chip, level, number, first line; a click opens that review with the finding unfolded | The delivery note, **whole**: when `delivery_long`, its message is read (`GET /api/messages/{delivery}`). Then the evidence: command, copy, result, when |
| Review | The task reviewed (chip) and the commit (`reviewed_sha`, once delivered). Its own `text`, its notes | Findings grouped P1, P2, P3 with counts; a row is the number, the first line and the state ("accepted → `i14#11`" with `fix_task`), and unfolds to the whole text, when it was found, and the teamlead's decision note. Then the delivery note, then the evidence. Columns 1 : 2, as today |
| Gate | `text` (commands in code blocks have "copy"), its notes, "the task before it was dropped" | While it waits: "pass", "fail…" with its text. Every answer written: result, text, when, and a refused one's receipt in today's words |

A finding is named by its number in the review ("finding 2"), as now: numbers run over the
whole review, so the present version's `P3-1` form would mislead.

**Empty**: not started; not delivered yet; no findings yet; no findings; "no checks were run"
on delivered work without evidence. A gate not waiting yet says so and has no buttons. A
dropped task says "dropped" in its head and shows what it has.

**Read**: the panel's own `GET /api/tasks/{id}`, live on `work` and `inputs`; a refusal is
"not here", a failure the usual retry. The flow's placeholder rule holds: the panel's place is
there at once, its text when read.

**Nothing pressed moves by itself** (page.md 10). The gate's buttons are the first thing in
Output, and what may arrive (an answer) goes below them; an addition to the gate grows Input
only. Where Output is under Input, an addition that arrives while the panel is open waits
behind "1 new addition" in a place kept for it. A "fail" being written is kept by task id for
as long as the page is open, one draft with the row in "needs you".

## 3. The right column

### 3.1 A task's thread

Its head is **one line that names the task**: `i14#9 <title>`; a click on it shows the panel
if it was closed. Nothing else of the task is there. Then the messages and the box, as today;
the default recipient stays the teamlead, and the agent that did the task is picked or @'d.

A record in the conversation is **one line and a link**, as a merge request is today: who, what,
the task's name, "see the result". The line says what happened then, not the state now.

### 3.2 Every row

The 13 the ground document calls a record or an action, then the 7 it calls both. "The
user decided" covers only that the content is not in the right column.

| # | Thing | After this change | Mark |
|---|---|---|---|
| 1 | The thread's head: kind, state, line, agent, dependencies, models | The panel's head. The thread keeps the task's name in one line | Out of the thread: USER. The one line: PROPOSED |
| 2 | The evidence in the head | The panel, Output | USER |
| 3 | "A task was created" (the root) | In the channel: one line with a link (its replies hang under it). In the task's own thread: not drawn, since the head says it | PROPOSED |
| 4 | "Assigned to you" | Hidden with workriver's messages to agents, shown by the same switch. It is workriver's fixed text, though the teamlead's command signs it, so the switch's rule gains this one kind | PROPOSED |
| 5 | Each finding | The panel, Output. No line of its own: the review's delivery line has the counts | Content: USER. No line: PROPOSED |
| 6 | A gate answered (to the teamlead) | The panel, Output. The message stays under the switch, one line when shown | Content: USER. The rest as today |
| 7 | Merge request, merge result | As today: one line, a link to the merges | PROPOSED: no change |
| 8 | An agent stopped, closed, restarted, out of quota | As today: one line, a link to the agent; to an agent, under the switch | PROPOSED: no change |
| 9 | An idle reminder | As today: under the switch | PROPOSED: no change |
| 10 | An intent abandoned or superseded | As today: one line | PROPOSED: no change |
| 11 | A to-do started | As today: one line (decision 134) | PROPOSED: no change |
| 12 | An approval settled or expired; a question that cannot be shown | As today: on its card | PROPOSED: no change |
| 13 | "Needs you" | As today, the column's second choice (decision 128) | PROPOSED: no change |
| 14 | An approval request | **Stays a card in the conversation**: the agent asks a person and waits for the answer. The panel has the line of 2.2 | PROPOSED |
| 15 | A model's question | The same | PROPOSED |
| 16 | A denial, "approve one retry" | The same | PROPOSED |
| 17 | A gate | Text, additions, buttons and answers in the panel; the row in "needs you" keeps "pass" / "fail…". In the thread one line, "gate `i14#8` is waiting for you", with a link and no buttons | Input in the middle: USER. The rest: PROPOSED |
| 18 | A delivery and its note | The note in the panel. In the thread one line: who delivered, for a review the counts by level, a link | Content: USER. The one line: PROPOSED |
| 19 | A line's and a team's handoff | As today, a card with its text: the teamlead tells the manager, it is of no one task, and its whole text has no other place | PROPOSED: no change |
| 20 | "What you sent did not get through" | As today, beside where it was sent (decision 127) | PROPOSED: no change |

An address or a link that names one of the messages no longer drawn (3, 4, 5) still draws it,
as one line, as the switch's rule does today. What counts as read is untouched: none of them
is a message to the user.

### 3.3 "Needs you"

- A gate's row opens the **panel** in the middle, and the right column **stays on "needs
  you"**, so several can be gone through. Today it opens the thread at the gate's card.
- A gate's row says "2 additions" when it has any: its buttons can be pressed without opening
  the gate. PROPOSED; needs the count of section 4.
- An approval's row opens its card in the thread, as today, and the panel with it (its address
  names the task). A message's row is unchanged.

## 4. What the API must add

All stored already; no schema change, no new route, no new right. `{at}` is the row's
`created_at` as text, as `GateNeed.since` is.

| Where | Field | Source |
|---|---|---|
| `Note` | `at` | `note.created_at` |
| `Evidence` | `at` | `evidence.created_at` |
| `Finding` | `at` | `finding.created_at` |
| `GateAnswer` | `at` | `gate_answer.created_at` |
| `GET /api/tasks/{id}` | `cause_finding`: the whole `Finding`, beside `cause` | `WorkStore::finding`, in the same view. Left out for a reader who may not see it (`findings_seen`, R8). Put in `views::TaskParts` as `answers` is, so that a conversation's cards do not each read one |
| `GateNeed` | `notes`: how many | A count over `note_task` |

Added fields only: the CLI's structs pass over what they do not name. When a finding was
decided is **not** stored on its own (`updated_at` moves again when a fix task is first
linked), so the panel does not say it.

## 5. The present components

| Present | In `next/` |
|---|---|
| `work/TaskDetail.tsx` | **Written anew** as `intents/TaskPanel.tsx`, with its layout classes copied: two thirds of it is units, commits, sessions, terminals, templates and drafts the new model has not |
| `content/Prose.tsx` | **Carried**: its cut-and-measure part becomes an exported `Fold`, used by the old page with the old Markdown and by the panel with `next/app/MarkdownView` |
| `Added` (in TaskDetail) | **Written anew**, about 20 lines, the same look: the author is an id, no pictures, never the user |
| `Checks` (in TaskDetail) | **Written anew**, about 15 lines; `.check`'s CSS carried. No tick or cross: a result is free text |
| `work/Findings.tsx` | **Written anew** on `ui/primitives/collapsible`; `.fgroup`, `.frow`, `.fchev` carried. The row's right side and all of Decide have no source here. No scroll area of its own inside the panel's |
| `work/GateForm.tsx`, `GateSteps.tsx` | Not carried. `Verdicts` and `Answer` of `next/chat/cards/Gate.tsx` move to `next/intents/` and serve the panel and "needs you" |
| `conversations/Discussion.tsx` | Not carried: the thread is that place (USER) |
| `ui/CopyButton`, `ui/Tip`, `agents/Mark`, `lib/storage` | As they are. `lib/useResize` sets a width; the height bar needs it to take an axis |

Gone from `next/` at the end: `chat/TaskHead.tsx`, the gate's and the finding's card, the
delivery card's note.

## 6. In the present panel and not in the new model

**Not built now.** The user has the list, with what to do instead, and names what should come
back (templates, with their done / left out, are not in it: they come after the cutover): a gate's "problem" as itemised
findings; a note with "pass"; pictures and options in a gate's answer; files on a delivery,
evidence or finding; evidence marked passed or failed; a finding's impact, place and
suggestion as fields; "draft conclusion"; a task's own commits; who dropped a task, when and
why, and the user dropping one; running a gate's command from the page.

## 7. The spec, rewritten

### 7.1 page.md

**3.2, the rule.** Its first sentence stays: a thing's whole content is in one place. Added
after it: "**A task's record is in the middle, what is said about it is on the right.** The
right column is where agents talk with agents and with people (the user, 2026-12-26); a record
appears there as one line with a link. A request an agent waits on (an approval, a question, a
denial) is talk: its card is its one place." In the table:

| Thing | Its one place | References elsewhere |
|---|---|---|
| A task: its facts, its text and the notes added to it, its delivery note, evidence and findings; a gate's text, additions and answers | Its panel, under the flow (middle, section 5.1a) | Its node; its chip; its thread's head (its name); one line in a conversation for its making, its delivery, a gate's waiting; a gate's row in "needs you", with "pass" / "fail…" |
| An approval, a model's question, a denial | Its card in the task's thread (right) | A row of "needs you"; "is waiting for you" on the panel |

(The first replaces the row "A task: its facts" and, but for approvals, the row "A task's
delivery note, findings, gate, approvals".) The rows of a message, a line, the merges, an
agent, a machine stand.

**5.1.** "Nothing else: the rest of a task is in its thread's head" becomes "Nothing else: the
rest of a task is in its panel (5.1a)". "A click on a node picks it … and opens its thread in
the right column" becomes "… opens its panel under the graph and its thread in the right
column". Section 2 of this file becomes **5.1a**.

| Section | Change |
|---|---|
| 1, "A click on a task" and "Cards" | The panel and the thread; no gate, delivery or finding among the cards |
| 2, row `work/` | "the task's facts head its thread" becomes "the task's panel is under the flow, as the present page has it" |
| 3.3 | `?task=`: the flow, the node picked, its panel and its thread; `right=channel` added |
| 3.4, a task's row | "its thread open" becomes "its panel and its thread open" |
| 7.1, "A task's thread" | Section 3.1 of this file; the whole note by default moves to 5.1a; the root is not drawn in its own thread |
| 7.1, the switch; 8.1's first paragraph | "The record kind has no part in this choice" gets its one exception: `assigned` |
| 7.2, a gate's row | Opens the panel, the column stays; "N additions" |
| 8, first paragraph; 8.1's rows of a task made, a delivery, a finding | A gate is answered in its panel or its row; one line each, a finding none |
| 8.2 | Moves to 5.1a as the gate's Input and Output; its rules (150, every answer listed, a dropped predecessor) unchanged |
| 10, W26 | Where: "its panel; its row in needs you" |
| 13 | Esc's order; below 960 px a node opens its panel in "work" |
| 5.1, a node | The kind's name after the number |
| 14.1, `tasks/{id}` and `needs` | Read by the panel; the fields of section 4 |
| 15, item 5 | "One read beside item 4's; a long note's message is a second" |

### 7.2 chat.md

Section 6's table and section 7's rule, "every notice is a message with an @", **stand as they
are**: they say what is written, for whom and how it is delivered. Three sentences change, all
about drawing: section 1's "A task's text, its worker's questions, its delivery, its findings
are replies there" loses its text and findings as seen on the page ("the messages of its
making, delivery and findings are in its thread; the page draws them as one line or not at
all, page.md 8.1"); section 7's "The page draws it as a card" becomes "The page draws it by
page.md 8"; section 9's last paragraph names `assigned` with the hidden ones. wire.md 4's
"a thread's head" becomes "the panel's chips".

### 7.3 For the kinds

data.md's `task` table: `kind` is a name of the list, `behaviour` one of the four. README's
term "task", permissions.md's T5 (the kind must be in the list) and agents-cli.md's `task add`,
with a new row for `task kinds`; code.md's "Not in the new model" for the template library
becomes "after the cutover", as the user put it.

## 8. The kinds of task, defined in a file

**USER** (2026-12-26): «kind不写死 用yaml定义，然后给teamlead 类似worriver getnodekind 这种 能做吗».
Everything else in this section is **PROPOSED**. The four fixed kinds came from the first
draft's data table and were never put to the user. Not in here: templates (after the
cutover), any order of steps, any rule that one kind follows another.

### 8.1 Two levels

A **behaviour** is what the rules hang on. It stays in code, and there are four: `implement`,
`research`, `review`, `gate`. A **kind** is a name on one of them, from the list.

| Behaviour | What hangs on it today |
|---|---|
| `gate` | No agent; it waits for the user and is in "needs you"; answered pass or fail |
| `review` | Findings, `reviews`, `reviewed_sha`; may be blind; counted on its line and shown with a merge request |
| `implement` | An agent's work. Listed in the line's merge request as its implementation |
| `research` | An agent's work. **Not** listed there: the one difference from `implement` in the code |

So `design` is on `research`: a merge request should not show the design as the implementation.

### 8.2 The list built in

`crates/workriver/kinds.yaml`, compiled into the binary. The first four names are the
behaviours' own, so the guides' examples and every command written today stay right. The
others are the present version's: its `design` and `tests`, its three reviewers, its three
gates (`decide`, `test`, `deploy`; the first two under the plainer names `confirm` and `try`).
A `design-review` was there a step with the architecture reviewer; here it has a name.

```yaml
- name: implement
  behaviour: implement
  label: { en: implement, zh-CN: 实现, ja: 実装 }
  when: The work itself, with its tests.
- name: research
  behaviour: research
  label: { en: research, zh-CN: 调研, ja: 調査 }
  when: A question answered by reading or trying. The delivery note is the answer.
- name: review
  behaviour: review
  label: { en: review, zh-CN: 评审, ja: レビュー }
  when: A review that none of the named reviews fits.
- name: gate
  behaviour: gate
  label: { en: gate, zh-CN: 关卡, ja: ゲート }
  when: Something only the user can do, that none of the named gates fits.
- name: design
  behaviour: research
  label: { en: design, zh-CN: 设计, ja: 設計 }
  when: Settle the shape of the work before code. The delivery note is the design.
- name: tests
  behaviour: implement
  label: { en: tests, zh-CN: 测试, ja: テスト }
  when: Tests written as a piece of work of their own.
- name: design-review
  behaviour: review
  label: { en: design review, zh-CN: 设计评审, ja: 設計レビュー }
  when: A design against the project's rules, before it is built.
- name: code-review
  behaviour: review
  label: { en: code review, zh-CN: 代码评审, ja: コードレビュー }
  when: What is wrong in a change.
- name: security-review
  behaviour: review
  label: { en: security review, zh-CN: 安全评审, ja: セキュリティレビュー }
  when: Ways around what a change guards. For a change that touches input, access or a secret.
- name: architecture-review
  behaviour: review
  label: { en: architecture review, zh-CN: 架构评审, ja: アーキテクチャレビュー }
  when: How a change is organized. For one that adds or moves much code.
- name: confirm
  behaviour: gate
  label: { en: confirm, zh-CN: 确认, ja: 確認 }
  when: The user reads something and says whether the work goes on this way.
- name: try
  behaviour: gate
  label: { en: try it, zh-CN: 试用, ja: 試用 }
  when: The user tries the result. Give the steps and what should be seen.
- name: deploy
  behaviour: gate
  label: { en: deploy, zh-CN: 部署, ja: デプロイ }
  when: The user deploys by hand. Give the commands in a code block with full paths.
```

Rules of an entry: `name` is 1 to 32 of `a-z`, `0-9` and `-`, once in a file; `behaviour` one of
the four; `when` not empty, at most 300 characters, English in the built-in list (agents read
it); `label` needs `en`, the other languages may be missing; no other key.

### 8.3 Who may change it: a question for the user

**Proposed: the built-in list and one file of the user's**, `kinds.yaml` in the data
directory beside `workriver.json`, the same format, read when the service starts.

- Its entries are added to the built-in ones. One with a built-in's name replaces it, except
  that the four basic names keep their behaviour. A built-in is not removed by the file.
- A file that is wrong stops the start with its path and the line, as a wrong `workriver.json`
  does. It is not passed over: names the user made would vanish without a word.
- No command or route writes it, so no agent can define a kind **through workriver**. Its limit:
  agents run under the user's own account and can write its files, this one as any other. What
  that could change is names and sentences; behaviours are in code, and the behaviour of a task
  already made is on its row.

| Alternative | Why not now |
|---|---|
| Built in only | About 60 lines less. A new kind then needs a new build of workriver, which is hardly "not fixed" for the user |
| A file in each project's repository | Whoever can commit, an agent too, defines kinds; the data service has to read a repository on another machine; two projects may give one name two behaviours |
| Kept in the database, changed on the page | A table, routes for the user alone, an editing page in three languages: about 500 lines. To be looked at with templates, which need the same |

### 8.4 Reading the YAML

The `saphyr` crate, as the present version's templates are read (`main`:
`server/planning/templates.rs`): each node knows its place, so each refusal names its line
("line 7: behaviour \"gates\" is not one of implement, research, review, gate"). That file's
helpers `text`, `word` and `keys` are carried.

- MIT OR Apache-2.0; 0.4.1 of 2026-11-25, five releases since October (crates.io). `main` has
  0.4.0. A package of 70 KB, used without its `encoding` feature. It brings `saphyr-parser`,
  `arraydeque`, `ordered-float` and `num-traits`; `hashlink` and `thiserror` are here already.
  What it adds to the binary was not measured.
- Turned down: `serde_yaml`, which its author has archived; JSON, which the service reads
  already, since the user asked for YAML; a reader of our own.

### 8.5 The command

```
$ workriver task kinds
implement (implement) The work itself, with its tests.
code-review (review) What is wrong in a change.
try (gate) The user tries the result. Give the steps and what should be seen.
...
```

- It reads the new `GET /api/kinds`: name, behaviour, labels, `when`, in the list's order.
  Any signed-in caller may; it holds no record of a project, so a blind reviewer may too.
- `workriver task add --kind NAME`: the **service** checks the name, since the list is on its
  machine and an agent's CLI may be on another. The CLI's fixed list of four goes. An unknown
  name is refused with every name and its behaviour, so that one refusal is enough to go on.
  "Only a review is blind or reviews a task" is asked of the behaviour.
- `guides/plan.md` gains "`workriver task kinds` lists the kinds of task and when to use each";
  `guides/review.md` "use the review kind that fits". Neither says which a piece of work must
  have. The brief does not print the list: it is read often, the list once.
- `task list`, `task show` and the brief print the kind's name where they print the kind.

### 8.6 The data and the page

- **Both are stored on the task**: `kind` (the name) and a new column `behaviour`. With the
  name alone, a kind changed or removed would change what an old gate is, and the queries and
  the partial index that ask for a gate or a review would need the list. Today's `kind = 'gate'`
  in SQL becomes `behaviour = 'gate'`. The schema is edited in place, before release.
- **The API gives both**: `behaviour`, and `kind: { name, label? }` with the labels by
  language, wherever a task has its kind today, and in `GateNeed`. An object and not a text on purpose: the
  page's present `task.kind === 'review'` then fails to compile, where a text would pass and be
  quietly false. The page needs no second read.
- **Where the page shows it**: the panel's head; the node, after the number; the row of "needs
  you" ("Try it: ..." where it says "Gate: ..."). The node's shape and all of section 2.3 go by
  the behaviour.
- **A label is content of the list, not UI text**: it is not in the i18n dictionaries, and
  `head.kinds.*` goes from them. Missing in the page's language: English; no label at all: the
  name.

### 8.7 A kind no longer in the list

Its tasks keep working, since the behaviour is on the row, and are shown by the stored name.
No new task can be made with it. The same holds for a name that came from a file since removed.

## 9. Slices

Each can be merged and shown, and takes a thing out of the right column only when it is in the
middle. Lines are estimates, product / tests.

| # | Slice | Product | Tests |
|---|---|---|---|
| 1 | **The panel for implement and research**: the split, the address (`right=channel`, a task means flow), Esc, narrow width; head, Input, Output; the API's `at` on notes and evidence and `cause_finding`. For these two kinds the thread's head becomes one line and the delivery one line. A review and a gate open the panel with head and Input, their thread as it is | 520 page, 90 Rust | 380 |
| 2 | **Review**: findings grouped and unfolding, a cause's link landing on its finding, `at` on a finding; the finding cards and the review's delivery card go | 190, 10 | 180 |
| 3 | **Gate**: the verdicts and answers in the panel, one draft with "needs you", the row's click and "N additions", `at` on an answer; the gate card goes | 170, 40 | 240 |
| 4 | **What is left on the right**: `assigned` under the switch, the root not drawn in its thread; `TaskHead` and unused words deleted; the text of section 7 into the spec, this file removed | 60 (and about 250 deleted) | 90 |
| 5 | **Kinds from the list** (section 8): the YAML and its reader, `behaviour` beside `kind`, `task kinds`, the guides, the labels on the page. Of it the user's own file: 50 / 40 | 60 page, 260 Rust and YAML | 220 |

About 1,400 lines of product and 1,110 of tests. Slice 3 can go before 2. Slice 5 depends on no
other and is better early: every task made before it has only the four names. The user can look
after slice 1.

**Until slice 3 the additions to a gate are shown by slice 1's Input**: a teamlead's addition
to a gate is drawn nowhere today, so it should not wait.

**Tests.** Unit (vitest): each kind in each state, with and without notes, evidence, findings,
a cause; a long note read whole, and its failed read; a text cut and opened; a gate's draft
shared by its two places; the thread's one-line records; the switch and `assigned`; the
address's new forms, both ways. Rust: the new fields; `cause_finding` absent for a blind
reader. The kinds: the built-in list reads and holds the four names; each refusal's line; a
user's entry added and replacing; `task add` with an unknown name refused with the list; a gate
of a removed kind still waits, is answered and is shown by its name; a label missing in one
language. Page tests (Chromium and WebKit): a click on a node opens the panel and the thread,
the node in view; a note added to a gate is seen in the open panel, and the buttons have not
moved (a row in `still.spec.ts`); a gate answered in the panel leaves "needs you"; "←
channel" keeps the panel, ✕ closes it, Esc in order; a chip pressed from the code view lands on
the flow. Existing ones to change: `conversation.spec.ts`, `needs.spec.ts`, `still.spec.ts`,
`perf/conversation.perf.ts`, which look for the thread's head and the cards. Perf: item 5
(200 / 500 ms) measured with the long thread opening beside it.

## 10. Limits

- **A gate passed without having seen an addition stays possible**: one written between the
  read and the press. The answer does not say what the user had seen, and this design adds no
  such check.
- The mock is a picture: heights, the 55 %, the 560 px are chosen by looking, not measured. The
  graph's re-centring on a split was read in the code, not tried.
- The present version's pictures were taken of its sample mode with this design's sample text,
  not of the user's data. They have no template list, no "Questions" box and no "suggests",
  because the sample tasks used carry none.
- The user's screenshots were known here from their description only.
- How often a task has notes, or a review text beyond its title, in real data: not read.
- An agent's `blocked` covers an approval and a question alike; whether it can be set with no
  card in the thread was not checked.
- `saphyr` was not compiled in this tree, and what it adds to the binary was not measured.
