# next: the task panel in the middle, the right column for conversation only, and the task's record as the present version has it

A design. The user has approved the panel and the right column as drawn («面板以及右侧边栏 现在这次画的版本做», 2026-12-26); the record is built by section 9. When all of it is built its rules are in
[page.md](page.md), [chat.md](chat.md) and the files section 7 names, and this file is removed.
To look at: [page-mock/task-panel.html](page-mock/task-panel.html) (twelve screens, light and dark).

**The standard.** The present version's task, unit and finding are the specification. The new
version differs from them only by this list; **whatever else differs is a defect to close, not a
question**. Section 6 has every fact and act, one row each.

| Item | The new version |
|---|---|
| (1) | Where the present version says "the manager", it says "the intent's teamlead": who makes, assigns, decides, drops. No more than that: **what the user can do stays the user's** |
| (2) | The shortcuts into a conversation (ask the agent about a result, ask the manager, discuss with the agent, the terminal) are the new conversation: a channel, a task's thread, an @ |
| (3) | A task belongs to an intent and is named `i14#5`. The unit is there, as the line |
| (4) | No templates until after the cutover: no steps, no "done / left out / not done" |
| (5) | Each kind of record has its own table, in place of one table of events for all. Who, when and why are columns on those rows (2.12) |
| (6) | Not wanted now: a gate's "problem" as itemised findings; "Run" beside a command; the mark that a task's work grew beyond what came before it («新版现在不要这个 任务扩大了的 计算了», 2026-12-26); the kinds in YAML (the sub-kinds may be defined from outside after the cutover: 8) |

What is to be done, in three parts:

1. **The page.** A task's detail goes to a panel in the middle; the right column keeps
   conversation.
2. **The record gets back what the present version has**: sections 2.4 to 2.16 and 8.
3. **What happened**: who did it, when and why, for a task, a finding and a line (2.12), the last time each.

Marks: **USER** the user's own words cover it; **PRESENT** it is as the present version has it, so
it needs no question; **PROPOSED** this file's choice.

## 1. The user's words (2026-12-26)

1. «现行版本的中间栏的详细都应该保留 包括task的输入输出 gate的输入 review的输入»
2. «反过来右侧边栏塞了什么不应该塞得东西进去了？ 右侧边栏的意图是agent和agent，agent和人对话的地方，现在把task硬塞进去了？»
3. Templates come **after the cutover**, not never: «没有模版是因为现在有模板也会大量废弃节点，应该标注成main切换之后做吧»
   (an earlier «这个我确认过，现在的版本不需要» is about the version now). Of who decides a finding: «这个是对的»,
   which 9 below makes exact.
   Asking the agent that did the task: «这个被右侧的对话的metion取代了».

The delivery note moved from the thread to the panel. On 2026-12-28 the user
replaced the 2026-12-13 rule to show it whole by default. Show a short note
under the output link and open a long one from the link (2.7).

4. Of this design's first version: «关卡没有输入栏了». The gate's input field is back (2.4).
5. The kinds of task: «任务的种类放进一个 YAML 文件 现在不做。基本上 任务种类和现行版保持一致». It ends an
   earlier wish for a file of kinds, and with it all this file said of one.
6. Of the picture of a review's findings: «UI的列表的箭头»; «这个不能和原来的显示一样? 已接收是是谁接手».
7. Of what the present version has and the new model has not: the gate's note, «输入栏指的是user的备注»;
   «关卡答"有问题"时，一条一条写发现（级别、影响、位置） 现在不需要»; «关卡的回答里贴截图 需要»;
   «关卡给几个选项让你点 需要»; «在页面上直接"运行"关卡里的命令 有复制按钮就可以»;
   «交付、证据、发现上附文件 需要 这个都应该显示在中央栏»; «证据标出通过 / 失败 需要»;
   «任务是谁、什么时候、为什么放弃的；你自己放弃一个任务 需要填放弃理由»;
   «发现的影响、位置、建议各自一栏；事后给发现加补充 为啥没有».

8. The standard: «先对齐整个对task的理解。 我理解基本上是和现行的task一致 最大的改动只有原来是manager做，现在委派到各自的inetent的teamlead，然后原来各种快捷跳转对话的地方改成新版的类似slack的对话方式。 理解一致？»
9. Of the second version's sentence that a finding has no "you can decide differently": «等等 这个理解不一致， 我的原意是和现行一样。只不过现行的manager的角色有teamlead承担，没有说过人可以驳回的机制也改掉».
   And of its "accept with a note" in place of "revise": «发现没有"修改"这种决定，用"接受"加备注代替。 这是什么». Both were this design's mistakes.
10. Of the unit: «没有 unit -》 重申一下设计上内部应该还是有这个的 就是你说的线».
11. Of tables and events: «另外我说改成单独的表，原意是改掉现行版所有的事件全部堆在同一张表里»; and of how who, when and
   why are to be kept: «新增一个事件的流水表就可以了？».

12. Of messages between agents in the right column: «agent → agent：一样 默认收起来»; and why: «不然比如说你给worker的那些说明都很长 显示在对话里很奇怪».

13. Of the second and third version's picture of "needs you" with a gate's whole form in the list: «这个还和现行版一样 做成跳转到task节点的链接 会很复杂？». It is simpler: 3.3.

14. Of what is not a task: «非task的 ，比如agent的操作许可呢», and of the answer in words: «html里面画出来». Drawn: screens 5, 11 and 12 of the mock.
15. Of how who, when and why are kept, which settles 11: «按加列。 流水表最后决定做不做» (2.12 and section 11).
16. Of the estimate: «几千行但是主要逻辑不都能直接从现行版拿过来？». Section 5 answers it, and corrects this file, which
   said "written anew" of parts that can be carried.

**The rule for the whole panel, from 1 and 6**: where the present panel shows a thing and the new
model holds the fact, it is drawn as the present panel draws it: the same order, words and
marks. 2.7 names every difference.

**What these words settle**: that the detail of a task, a gate and a review is kept in the
middle column (1), and that the right column is for conversation (2). **What they do not
settle**, and this file proposes: the exact layout, and each single removal from the right
column.

## 2. The panel

### 2.1 Where, and how it opens

- **USER**: in the middle column, with its Input and Output. As the present version has it:
  under the flow, the two side by side.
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
  tabs change the right column only. The address gains `talk=channel` (the task stays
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

As the present one: the mark (the agent's for its work; the eye for a review; the gate's own
icon), then kind · agent · state, in the present words ("Implement · worker-b · Done", "Manual
test · Waiting for you"; the kind's words: section 8), and "blind" with its mark. At its right the link's icon, and
✕, which the present panel does not need. Its ground is violet only while a gate waits
(page.md section 2: violet marks where the user acts).

The second line starts as the present one: harness · model, what the agent reported it ran,
or what it was started with when it reported none; both when they differ; "idle since <time>" while its
agent is idle on a task under way, with the background commands that run then, in the words of
the agent's line (page.md 5.3). After it, new: the
task's number and title, the line's **branch** (from the intent read; today's thread head
prints the line's id), the tasks it comes after, as chips.

**A request that waits.** One line under them, "worker-b asks you: to run a command · open the card", which opens **that
request's card**. It is drawn from the requests waiting in "needs you" (the read that number
already uses), for a row whose `task` is this one: the task its agent is doing. It is never
drawn from the agent's state: an agent is `blocked` as a whole, and its request may be of
another task, or in a channel. So a delivered task whose worker is blocked on the next one
says nothing; a request with no task (a manager's, an idle agent's) is in "needs you" and in
its channel only; a blind reviewer's is its review's.

### 2.3 Input and Output by kind

| Kind | Input | Output |
|---|---|---|
| Implement, tests, design, research | `text`, cut at the present height with "Show more". Each `note` as now: mark, "lead-14 added to what it asks · time", text; under the text, never merged into it, oldest first | **Its commits** (2.14). Then each numbered output with a link to the whole text and a short note inline (2.7), then **its files** (2.6). Not started: so |
| Review | "Changes of `i14#9` …", **the paths of that task's commits** (2.14), and the commit (`reviewed_sha`, once delivered); a review may have no reviewed task, then no such line. Its own `text`, its notes | The findings (below), then the delivery note. Columns 1 : 2, as now |
| Gate | `text` (commands in code blocks with the copy icon), its notes, both whole in a merge gate (page.md 5.1a), "the task before it was dropped" | While it waits: the answer's form (2.4). Every answer written: result, note, pictures, when, whether its message reached the teamlead, and a refused one's receipt in today's words |
| **All of them** | Under the rest, "Findings" as now: **each finding that caused it** (T5 takes causes for any kind): the eye, the review's kind, `P2-3`, its text; and what was added to it; a click opens that review with the finding unfolded | Under the rest, without a heading, as now: **the evidence** (T10 takes it for any task not dropped, a gate too): ✓ or ✗ (2.8), command, copy icon, result, **its files** |

**A finding's row**, the present `FindingRow`: under its level and count, a chevron, `P2-1`, the
first line, and at the right what became of it. The chevron is lucide's (`ChevronRight` folded,
`ChevronDown` unfolded), 14 px in a column of its own, so that **no text moves when the row
unfolds**: the first line stays where it is and only then may wrap. Unfolded, in
this order: "Suggests accept: " and why; "If left: " the impact; "Where: " the places; its files;
the additions, each with who and when; "Note: " and the decision's note; **the buttons to decide it**
(2.11). What it does not have is left out.

| State | At the right | The first line |
|---|---|---|
| `open` | "+1", its additions; "Suggests accept ·"; the teamlead's mark, "The teamlead decides" | |
| `accepted` | The agent icon, "Accepted by the teamlead"; with tasks it led to: "· Leads to" and each task's chip with its state ("To do", "Running", "Done", "No longer needed") | |
| `revised` | As `accepted`, with the pencil and "Revise", the present panel's own word; the note says how | |
| `rejected` | The agent icon, "Rejected by the teamlead" | Quiet, struck through |
| `deferred` | The agent icon, the clock, "Deferred by the teamlead" | Quiet |
| `scheduled`, `done`, `dropped` | The clock and "Scheduled"; "Done"; "Dropped" and its reason (2.11) | Quiet |
| `open`, the user to decide | In violet, "Waiting for you", or "No teamlead running: yours to decide" | |

**Who**: the finding's `decided_by` says it (2.12): "by the teamlead", or "by you". The words name the role, never an
agent: the seat may have changed hands since; the agent's name is on hover. The open row's mark is
that of the teamlead now, from the intent's role row.
**Leads to** is every task the finding is a cause of, not `fix_task` alone, which is only the first (README 5.6).

The number is the present one, `P3-1`: its place within its level, in the order of `no`. Findings
added later are numbered after those there, so it never changes. The service works it out, once
(`Finding.name`), and the conversation uses the same.

A **`tests`** task may have findings too (section 8) and draws them so, after its note.

**Empty**: not started; not delivered yet; no findings yet; no findings; the present
"No tests were run" on delivered `implement` work without evidence and on its node, on no other kind. A gate not waiting yet says so
and has no form; its evidence is there already. A dropped task says "No longer needed" in its head,
then who, when and why (2.10), and shows what it has.

**Ids in the texts are chips** (page.md 3.4) here as in the conversation: the read brings the
names of the ids in every text the panel draws (section 4).

**Read**: the panel's own `GET /api/tasks/{id}`, live on `work` and `inputs`; a refusal is
"not here", a failure the usual retry. The flow's placeholder rule holds: the panel's place is
there at once, its text when read.

**Nothing pressed moves by itself** (page.md 10). The gate's form is the first thing in Output;
what may arrive (an answer, evidence) goes below it, and an addition grows Input only. Where
Output is under Input, an addition that arrives while the panel is open waits behind "1 new
addition" in a place kept for it.

### 2.4 The gate's answer: a note and pictures

**USER**: the input field is back, and pictures in it. **PROPOSED**: how.

**On the page**, the two results for the gate's kind (page.md 5.1a), neither picked at first,
then the note ("Note (paste screenshots here)"), "Add files" with its hint, the files each with
✕, "Answer". For a gate without options the first result allows a note and the second requires one.
Pictures alone do not say what needs changing or what failed. Files are
pasted, dropped or picked, with the limits and rows of the conversation's input box. **It is in the gate's panel and on its page** (page.md 5.4), with one draft, and nowhere else; "needs you" links to the page (3.3).

**What is written is kept by task**, as now, while the page is open: closing the panel, or picking another task, loses neither the
note nor the files; a refused answer leaves it as written, and so does a gate answered elsewhere or dropped: it stays under the answer that stands, until "Discard". A press turns the form off until the answer is read again, so that one is sent.

**Undo, for three seconds. PRESENT.** After "Answer" the form gives way to "Not sent yet → …" with "Undo" and "Copy message";
the page holds the answer three seconds and then sends it. Undone, nothing was sent and nothing is
recorded, and the form is there with all that was in it. The user's decision on a finding does the
same. It is held by task, outside the panel, so closing the panel in those seconds does not stop it. A page closed within the three
seconds has sent nothing, as now, and the gate still waits.

**In the service**, the smallest way: a gate's answer already writes a message in the gate's
thread to the teamlead ("The user answered the gate: problem.", then the text). **The files are
that message's files.**

| Part | Change |
|---|---|
| The results | `done` and `problem`, the present words, for `pass` and `fail`, in the store, the API and the message; `answered` comes with 2.5 |
| `Verdict::Done` | Takes a note that may be absent; the store's check "pass has no text" goes. The message has the note under either |
| `gate_answer` | One column, `message_id?`: the message of an accepted answer; none for a refused one |
| `POST /api/tasks/{id}/answer` | `done` takes `text?`. JSON as now, or `multipart/form-data` with a part `answer` and the files, read by the post's own reader, with the post's limits (20 files, 32 MiB in 60 s). The files are pictures or any other |
| Rules | W26 as it is, with `attachment.add` on the gate's thread as in W32. The files are stored before the unit; the answer, the message and the files' rows are one unit. Whether the gate takes the answer is asked before they are stored, by the function its write asks again: for one it does not take, no byte is stored and the receipt says why. A refused answer has no message, so no files: the page still has them, and the bytes go at the next start as a lost post's do |
| Reading | `GateAnswer.files`, by `message_id`. The bytes by R16, unchanged: whoever may read the message, so the teamlead too |

| Turned down | What it costs |
|---|---|
| A second message, the user's own, with the note and the files | Two messages and two deliveries to the teamlead for one act, and the same column to tie them |
| Files on the answer itself, by 2.6 | Only the user reads a gate's answers (R24), and the teamlead has to see the pictures; and the machine fetches a **message's** files for its agent (machines.md section 6), never a row's |

**What an agent opens**: the files of a delivery and of a gate's answer, with `workriver output
show`, and any message's, with `workriver chat show` (machines.md section 6). Of a check's, a
finding's or a note's file it sees the name, type and size: what an agent must act on in those has
to be in the words.

### 2.5 A gate that offers options

**USER**: wanted. It keeps the present version's meaning (`GateResult::Answered`): **a pick
answers a question**. It gives no leave to start or merge what comes next. The teamlead
decides what follows. A worker already waiting for that answer continues its task (2.15).

| Part | Change |
|---|---|
| Who sets them | The teamlead, or the worker adding a gate before its own task (2.15): `task add --kind gate --gate decide … --option ID=LABEL… [--require-note ID]…`, or the same with `--blocks TASK`. The teamlead may use `task edit` with the same options, replacing the whole list, `--no-options` empties it. T5 as it is. Refused on any other gate or task, as now, and **once the gate waits**: the user must not press words that changed under the pointer. Then the teamlead drops the gate and makes another |
| An option | `ID`: 1 to 32 of `a-z`, `0-9`, `-`, once in the list, never `other`; `LABEL`: one line, 1 to 200 characters. 2 to 8 options. **"None of these" is always there**, after them, added by workriver (`other`), and needs a note |
| What follows | As now, a task that follows a gate with options (`--after`, or a review of it by `--reviews`; the present version has the one list of inputs for both) is refused until it is answered: what comes next depends on the pick. The same where the options are edited in after it. The task named by `--blocks` is exempt, as it already exists |
| Stored | `task.options?`: a JSON list of `{id, label, needs_note}`, in the order given. Not the present A2UI form: nothing in the new model draws it, and this is all it says |
| The answer | `Verdict::Answered { option, note? }`; result `answered`, the present word; `gate_answer` has a column `option?` |
| `POST /api/tasks/{id}/answer` | One flat object, tagged by `result`: `{"result": "answered", "option": "hold", "text": "after the release"}`; with files as 2.4, the same object as the part `answer` of the `multipart/form-data` body (`Content-Type: application/json`). Refused, with nothing written, as a failure without a text is: an option not offered; `other` or an option that asks for a note without one; `answered` at a gate with no options; `done` at a gate with options. `problem` is open to every gate. **Asked whatever the gate's state is**, before any file is kept: only an answer the gate could take gets a receipt that it came too late |
| What the recipient (2.15) is told | The same message: "The user answered the gate: option `shared`.", then the note, then the files. The id and not the label: a system message holds no text an agent wrote (permissions.md 1.1), and an id cannot say anything. `task show` prints the options with their labels, and marks the one picked |
| Reading | `options` with the task (R7); `GateAnswer.option`; with an answer that was accepted, `told`: the message as its recipient was given it, its head and the next command too, which "Copy message" copies (R24). Of a merge gate's answer, what is next goes by the line's state when `told` is read, not when the answer was given: who copies it gives it to the agent now |

**On the page**, one list of radio buttons, none picked (page.md 5.1a): the options, with "say why" beside those
that need a note; apart by a line "None of these" and "Problem", each with what its note is to say;
the note; pictures; "Answer", off until one is picked. The head reads "Decision" with the scales. Answered: "Chose: LABEL", when, the note, the files. A pick not accepted because the gate did not wait yet is
shown by its id: its options could still change, and the words that id has now may not be those the user picked.

**As built (step 11).** The limits and the rules are the present version's; the record is the
list above, so nothing of `choices/` came along: what the user sees and picks is the same, the stored form is not.
The page makes the shape its component reads (`content/choice/`) from the list. **T5 and T5a** govern who may offer and edit
the options, W26 is the pick. A label is an agent's text: the page draws it as text, `task show` quotes it, and no
system message carries it. The message names the gate, what it asked about, the option's id (or Other) and the note.
It tells a waiting worker to go on with its task (2.15), or the teamlead that nothing follows from the answer by itself. A card carries the words of the option picked and
not the list.

**A text that must say something** (a note that is required, a label, a title, a delivery's note, a finding's words, the
reason of a drop, an addition, why a merge failed, an agent's name, a message) shows something: spaces, control characters, the marks chat removes and joiners alone
are none (`shows_nothing`, the present version's test). A joiner within a text stays.

The refusals' words are the present version's but for these:

| Where | Here | Why |
|---|---|---|
| One option only | "… takes at least 2 --option, not 1; to ask may I, give no --option"; of an edit: "…; --no-options takes the options away, and with neither they stay as they are" | The same; an edit without either leaves the list |
| `done` at a gate with options | "asks the user to choose; answer it with an option", for "submit answered --select ID" | The answer is a tagged body, not a command |
| `answered` at a gate without | "has no options; answer done or problem", for "has no choices; submit …" | The same |
| No option in the answer | The body is refused as not of its form, for "pick one option to answer" | The body's type asks for it |
| A label | One line also excludes tabs, other control characters and Unicode's line separators | The present version excludes only line breaks, in the same words |

### 2.6 Files on a delivery, on evidence, on a finding

**USER**: wanted on all three, and shown in the panel with the thing they belong to, not as
messages in the right column.

**One rule: a file belongs to one record, and whoever may read the record may read the file.**
A record is a message, a piece of evidence, a finding or an addition (to a task or to a finding).
`attachment.message_id` becomes `owner` (`message`, `evidence`, `finding`, `note`) and `owner_id`,
both always there; the indexes follow. The hash alone gives nothing, as now; the same bytes on two records are two rows and one file.

| Record | Its files belong to | Read by |
|---|---|---|
| A delivery | **The message of its note**, which it has already. So the machine fetches them for the teamlead with it, and no new owner is needed | R14, as any message's |
| Evidence | The row | R7; a blind worker what it wrote itself (R8) |
| A finding | The row, not its message in the thread, which the page no longer draws | R7; a blind worker its own (R8); the finding that caused a blind task: the id only, so not its files |
| An addition | The row, as the present version's additions have pictures | As the task or the finding it is on |
| A gate's answer | Its message (2.4) | R14 |

R16 reads: the row, then its owner through that owner's own read, which answers or refuses. No
other right is made, and no route: `GET /api/attachments/{id}` as it is.

| Command | |
|---|---|
| `task deliver TASK TEXT … [--attach PATH]…` | The delivery's. A finding's are named in its own entry (2.9), as those of each of several texts in its own (2.15) |
| `task evidence TASK … [--attach PATH]…` | |
| `task note TASK [TEXT] [--attach PATH]…`, `finding note` (2.9): a text, files or both, as the present command | |

- **Writing.** T9 and T10, with `attachment.add` on the record written (T20 gains the owners);
  a blind reviewer too, on its own. The bytes first, then the record and its rows in one unit, as
  a post. Nothing is added to a record later and nothing removed.
- **The request** is JSON as now, or `multipart/form-data`: the JSON in a part named for the
  route, and the files, which the JSON names by their place (`"files": [0, 1]` on the note, on each
  finding). Each file is named exactly once, or the request is refused.
- **Limits**: those of a post (20 files, 255 bytes a name, 32 MiB in 60 s), for the **whole
  command**, its findings together. **Its texts have 1 MiB of that together**, its JSON as sent (the
  note, the findings, a check's command and words, a gate's answer), with files or without; the
  service refuses more (`http.texts_too_large`) and the command line says the same before it
  sends: what is longer goes into a file. The file of `--findings` is not what is sent: it is read up to
  16 MiB, refused apart. So what one command adds to a task's
  read is at most that; `task show` reads up to 5 MiB, all the task's records together, and nothing
  bounds how many there are. The budget is one path today (`POST_ROUTE`, asked in the
  guard, in the machine's local listener and on both ends of the link): it becomes "a route that
  carries files", one function over them. A command kept while the machine is cut off keeps
  its files, as a post does.
- **Reading**: `files` on `Evidence`, `Finding` and `Note`, and `delivery_files` on the task, one read for
  all of the task's records. `task show` prints name, type and size under each.
- **In the panel** as the present one: under the note; at the end of the evidence's line; in the
  unfolded finding. Pictures as thumbnails, others as chips with their name; a click opens the
  viewer or downloads (`next/attachments/Files.tsx`). A folded finding with files has nothing
  that says so, as now. The delivery's one line on the right does not list them.

| Turned down | Why |
|---|---|
| A message for each, owning its files | Evidence would have to write a message nobody asked for, and the page would have to hide it |
| A table of files for each record | Three tables, three reads and three removals at the start, of one thing |
| A column for each owner, two of them empty | A check that exactly one is there, and three indexes, for what one word says |

**The limit of 2.4 is felt more here**: an agent told to fix a finding cannot open its picture, and
the machine's fetching (machines.md section 6) is for messages only. That step has to take in
these owners as well: `workriver file ID`, which has the machine fetch one file the agent may
read into the agent's own directory and prints the path. **PROPOSED for that step**; until then the
words must say it, and the guides do ("an agent cannot open a file; say in words what it shows").

**As built (steps 7 and 8)**: every file sent with evidence or with a note is that record's, so its
JSON names none. What the write asks (the right, the states, the texts) is
one function, asked before the bytes are stored and again in the write. The budget is the route's,
for its texts and files together, with files or without, in the command line as in the service.

### 2.7 Where it differs from the present panel, and why

| Present | Here | Why |
|---|---|---|
| "The manager decides", the crown; "Decided by the manager. You can decide differently" | The teamlead, with its mark | Item (1) |
| "Ask the manager"; "Discuss #1 with <agent>" on a gate; the "Questions" box; "Draft conclusion"; the terminal's button, "Waiting for you in its terminal" and what was answered there | The thread beside it, an @; an agent's request is a card there, and 2.2's line says one waits | Item (2) |
| `#9` | `i14#9` | Item (3) |
| The template's step and its done / left out / not done | Not there | Item (4) |
| "Problem" opens itemised findings; "Run" beside a command | The note; copy only | Item (6) |
| "Also reached <folders>, beyond #6", in Output and on the node | Not there | Item (6) |
| A delivery's long note is cut, with "Show more" | Its number and title, a link to all of it; a short one's text (1,200 characters, 12 lines) is there too | The user confirmed it on 2026-12-28, in place of the whole text of 2026-12-13 (section 1) |
| `task show` prints a delivery up to 4,096 bytes | Up to 1,200 characters and 12 lines, then the command that prints the rest | One bound for the page and the agents; an agent runs one more command for a longer one |
| A delivery and a gate's answer have no number | Each has one in its intent, `d1 v1`, listed and read by `output list` and `output show`; the teamlead is told it | What is built on can be named exactly |
| "Accepted" is not shown beside the chip | "Accepted by the teamlead · Leads to", the task's state in words | The user, section 1 (6) |
| A violet head on every panel | Only on a waiting gate | page.md section 2: violet marks where the user is to act («这两个颜色都不需要», 2026-12-02; «先按你推荐吧 反正ui好改», 2026-12-03). Asked again on 2026-12-26 («为什么特意用不一样的颜色»), violet always or only while it waits, with the rule recommended: «行», read as keeping the rule, and the user was told so |
| The head has no title | Number, title, branch, predecessors on the second line; ✕ | Added: the graph above can be scrolled away |
| The gate's commands after the additions | Before them | They are part of its text, not steps of their own (decision 150) |
| An answered gate shows its note only | The result and the time first | Added: stored here |
| "Answer" and "Problem" as two buttons, the options under the first; "OK" or "Done" picked at first | One list, "Problem" its last row, nothing picked | A refusal written into the note had been sent as the yes that was picked; every kind of gate reads the same |
| A gate's "Undo" stays while the answer is being sent; pressed then, it takes the page's own row away after the write went out | "Undo" goes when the answer is sent | The page would say undone of an answer that is recorded, and the teamlead told |
| Submitting a gate's answer drops its note and files; "Undo" gives an empty form | They are kept until the service has accepted the answer, whatever became of the gate; "Undo" gives all of it back | What was written is not lost by taking it back (2.4) |
| The form's button takes pictures only | "Add files": any kind, as the conversation's input box takes; the teamlead opens them with `output show` | A log or a trace says what a picture cannot (2.4) |
| Nothing but the form's going away keeps a second answer of a gate out | One unsent answer of a gate at a time, held by task | The same in effect; here the page's own record of it holds it, whatever panel is open |
| Adding to what a task asks is a typed command | "Add to what it asks" at the panel's foot | The user has no command line in the new version (services.md U7), so the act needs a place on the page |

The mock draws all icons as the built page will. "← channel" and "→ teamlead" stay characters:
the built page has them in its texts.

### 2.8 Evidence that passed or failed

**USER**: wanted. `evidence.outcome?`: `passed` or `failed`. `task evidence TASK --command C
--result R` needs one of `--passed` / `--failed`; `result` stays the words beside it ("41 passed"),
the present `summary`. It is the agent's word, as the rest of the row; nothing is concluded from
it: a failed check does not hold a delivery, as now. The page draws ✓ or ✗, with the words
"passed" / "failed" for a screen reader; `task show` prints the word. A command line of an earlier
build sends none: then no mark, never ✓.

### 2.9 A finding's fields, and what is added to it later

**USER**: asked why they are not there. The first draft's data table made a finding a level and a
text, and that was never put to the user. They come back as the present `NewFinding` has them.

| Field | Rule |
|---|---|
| `text` | The problem; needed |
| `impact` | What happens if it is left; needed |
| `places` | One or more file paths, with a line if there is one; needed. Text, never opened by the service |
| `external?` | Its number in an outside tracker (`system`, `key`, `url`), only kept and shown as a chip, as now |
| `suggestion?` | `accept`, `reject` or `defer`, and one sentence why. The reviewer's; who decides does so all the same |

**Writing them**: `task deliver TASK TEXT --reviewed SHA --findings FILE` (`-`: standard input), the
present option and its JSON: a list of `{severity, problem, impact, where, suggestion?, attachments?}`,
the files as paths. It **replaces** `--finding` and `--finding-file`: one form cannot leave a field
out by mistake. An entry that lacks one is refused with its place in the list and the field, and
nothing is delivered. A command line of an earlier build sends findings without the fields and is
refused the same: a machine has to be updated with the service, said in the refusal.

**Additions**: `note.finding_id?`; `finding note FINDING [TEXT] [--attach PATH]…`. As now, by the agent
that reported it, the teamlead of its intent, or **the user** (from the page), at any time after the
delivery, also when it is decided; a blind reviewer to its own. As now, whoever has open work for the
finding is told, and the teamlead, never the one who wrote it.
Shown in the unfolded finding, counted in its row, and under a task it caused.
**As built (step 8)**: by its reviewer and the teamlead, as T10 on the review's task, so also while
the finding is open; the user's own comes with the user's other acts (step 10). The teamlead is
told in the review's thread, with the reviewer's words; the agent of each task the finding caused
that is `todo` or `doing`, in that task's thread, by a fixed sentence that says to read the task
again, whose `task show` has the finding whole, by its name (`P2-1`), each addition with who and when. A
delivery's note, its findings and an addition are cleaned as a message is (chat.md 3.2) before anything is
asked of them: one with nothing left is refused, and no file of it stored. The agent of a blind task is not told: it reads of
its cause the id alone.

**The user adds to what a task or a gate asks. PRESENT**, by the same table: "Add to what it asks" at the
panel's foot, and on a gate's page at the foot of its Input (page.md 5.4), while the task is not done; text and files. `note.by` is the user or an agent. The
task's agent is told when it is at work on it, whoever added it, a blind one too, since it is part of its own
task; else it reads it at `task show`. On the panel: "You added to what it asks · time".

**What a task asks is not rewritten once it is started.** The present version never rewrites it; it
only adds. Today `task edit` rewrites title and text at any time and keeps nothing. It is refused
once the task is started, or once the gate waits, and names `task note`.

### 2.10 A dropped task: who, when, why

**USER**: wanted, and a drop needs its reason. The state is the row's, as today; who, when and why are
its columns `dropped_by`, `dropped_at`, `dropped_why` (2.12). `task drop TASK --reason WHY`, as the present command, or TEXT in its place: without why, refused.

As the present panel: between the head and the Input, "lead-14 marked it no longer needed, time",
then the reason. The user's own reads "You marked it no longer needed".

**The user drops a task. PRESENT**, restored: today only the teamlead may (T7), and nothing decided that
the user loses it. At the foot of the panel of a task not done, "No longer needed", which opens a
field for the reason and two buttons.

- A row beside T7: `task.drop` · the task · user · the intent under way, the task not
  delivered, answered or dropped; the reason. `POST /api/tasks/{id}/drop`, the same route.
- **The teamlead is told** by a system message in the task's thread: "The user dropped this task.",
  then the reason, which is the user's text (as a gate's answer is). As now, the task's agent is told
  the same when it is at work on it; it is not stopped.
- What waited on the task is as with the teamlead's drop: a gate waits and says so (X17).

**As built (step 10)**: a panel that is open when its task is dropped says who, when and why in its foot, in one line of text, so
that nothing in it moves; opened after that, between the head and the Input. A finding the task answers stays `scheduled`, as on `main`. The
same drop of the user's again, after an answer that was lost, writes nothing more. The user's addition to a task (2.9) is told to the
teamlead as well as to its agent at work. A blind worker reads the additions to its own task, which are part of what it
asks. **The user adds no task from the page**: the present page has no such control (`main` has the command alone), so none was built. The panel's least height is 36 px more, the foot's. The commits of a
task (2.14) and the line (2.16) are later steps'.

### 2.11 The decision on a finding

**Four decisions, as now**: `accept`; **`revise`**, to be fixed the way the note says, which it
therefore needs; `reject`; `defer`. A revised finding leads to work as an accepted one does, wherever
the rules say "accepted" (T5's cause, a merge request's unhandled ones). A teamlead's decision needs
its reason, as the manager's does now.

**The user decides too. PRESENT.** T11 today has the teamlead alone; the user's row beside it:

| | The teamlead (T11) | The user |
|---|---|---|
| An open finding | Yes, when the intent's findings are the teamlead's | Yes |
| One already decided | No: "only the user changes a decision", as now | Yes, to another decision, or `revise` again with another note; not once it is `scheduled`, `done` or `dropped` |
| The note | Needed | Needed for `revise` only |

- **On the page**, in the unfolded finding: the note's field and the four buttons, the suggested one
  marked, "Revise" off until there is a note. On an open one; and on one the teamlead decided, under
  "Decided by the teamlead. You can decide differently:". Undo as 2.4.
- **What comes while it is unfolded moves no button** (page.md 10): an addition, or a decision made meanwhile,
  waits behind "1 new addition · The decision changed", in a place every unfolded finding has under its additions;
  the row above says the new state at once. The user's own decision made there is drawn as it is read.
- **Who and when**: the row's agent icon names the agent that decided, as recorded, for a pointer, the keyboard and a
  screen reader; the details begin the decision with "Decided by … · time".
- **The same decision sent again** by the user (the same note, as cleaned) changes nothing and is answered as the first.
- **The teamlead is told** in the review's thread (**a blind review's: in the intent's channel**, for the message names
  other tasks and their states, and a blind reviewer reads its thread still), as the manager is now: the decision, "This changes the
  earlier decision (it was …); the user's decision stands", the tasks already made for it with
  their states, what to do next, and the user's note.
- `POST /api/findings/{id}/decide`, the same route; `finding decide FINDING revise TEXT`.
- **Whose they are to decide** is set per intent, by the user alone, as now: `intent.findings`, `teamlead`
  (when nothing is said) or `user`, in the intent's edit dialog. "Waiting for you": the
  intent's are the user's, or its teamlead does not run (one recorded as closed never does, whatever its team's state and wherever its machine is). Such a review is a row of "needs you" (page.md 7.2). The
  teamlead is told when the user changes whose they are.

**A deferred finding has a place. PRESENT**, and where it is follows the user's «原来的backlog没啥用。 合并成待办吧»
(decision 129): the project's to-dos get a last group, "Put off", with the deferred findings of its
intents. As now, the user picks several and either **has them done together** (one message to the
teamlead of the intent they are of, while it is under way; `scheduled`, and `done` once a task they
caused is delivered) or **drops** them with a reason, which is kept with each: all of them together at most 1 MiB. Both are the user's alone (W37), as in the present version,
where they are of the kinds only the user records. A task dropped leaves its findings `scheduled`: another task may
answer them, or the user drops them. In the counts of a merge request a scheduled one is still put off, a done one
accepted, a dropped one rejected; none holds the merge.

Where the group differs from the present backlog: it has findings of reviews alone (the new model has no finding
without a task), so nothing asks which intent they go to; one that is `scheduled` can be picked too, to be dropped
(the present page only shows it, and the rule allows it: with no other way for the user it could not be dropped).

**A task answers several findings, of several reviews**, as now: `task_cause` (task, finding) takes the
place of `task.cause`; `task add --cause FINDING…`. `finding.fix_task` goes: "leads to" is read from it.
A single cause is read whole as `cause_finding`, several as `cause_findings`: a finding is sent once, whatever its size.
Reads keep `cause`, `cause_finding` and `fix_task` for a command line of an earlier build, which knows of one: the one
when there is one; of several, a sentence in its place that it must be updated, and no finding. This build's reads them
from an earlier service, and names a single cause as that one takes it.
Under a task, each finding that caused it has its own files and additions below it;
with several, what is added while the panel is open is held at any width.

### 2.12 Who, when, why: columns on the rows

**USER**: «按加列。 流水表最后决定做不做». Each fact is the last time it happened, not a history. It is written by the
same update that changes the state, so the two cannot differ, and read with the row, by the row's right.
`by` is `user` or an agent's id; a time is a text as `created_at` is.

| Row | Columns | Written by | Step |
|---|---|---|---|
| `task` | `dropped_by?`, `dropped_at?`, `dropped_why?` | `task drop`, the user's drop | 10 |
| `finding` | `decided_by?`, `decided_at?`, beside today's `decided_note`; `decided_before?`: the state it had, when a decision is changed | A decision; "Put off" dropped, whose reason is the note | 9 |
| `line` | `ended_by?`, `ended_at?`, `ended_why?` | `line close`, `line drop`, the user's end; cleared by `line reopen` | 15 |
| `task` | `made_by`, `started_at?`, `delivered_at?` | `task add`, `task start`, the first `task deliver` | 5 |

The user's words settle that columns are used. The last row and `ended_at` are **PROPOSED**: section 6 has "who made it; when it
was made, started, delivered" and "ended: by whom, when", and no row holds them today. When a task was made is its `created_at`.

**What needs no such column**, being a row of its own with its author and time: an addition, a check, a gate's answer, a
commit linked by hand (2.14).

**Messages.** The card with no recipient for each finding is not written any more: the finding's row has it. "A task was
created" stays, being the root the task's thread hangs on. A delivery, a handoff, a gate's answer, a decision stay: they tell somebody.

**What columns do not keep**, and the present version does: a decision before the one before, and the note
of a decision that was changed; an earlier correction; an earlier end of a line that was reopened. Whether that is wanted is section 11.

### 2.13 A delivery corrected afterwards

**Not carried** (the user's decision on numbered outputs, 2026-12-28): a delivery is a version (`d1 v1`), and a version
handed in is not changed. There is no `--amend`, no `--instead` and no "corrected <time>".

### 2.14 A task's own commits

**PRESENT, built.** A commit is a task's by the optional trailer in its message, `Task: i14#9`, or by hand. The rules stand in page.md
5.1b, data.md (`commit_link`), permissions.md (T21, W40) and agents-cli.md.

- **The trailer is optional** and matches within the line's intent only. A commit
  without one can be linked by hand. The task guide and `task show` say that it is
  optional and what it does: the page shows the commit under its task.
- **By hand**: `commit link HASH TASK`, `commit unlink HASH`, by the task's agent, the teamlead or the user; one for a commit, the
  later one standing. **Checked against the line's code that has arrived**: the beginning of an id is looked for there and refused when
  it is not found, with the word to give the full id. **A full id that is not there yet is recorded unchecked** (the user, 2026-12-29), for a commit arrives only
  after the turn it was made in, and the answer says so. One that is there and is not the line's is refused.
- **Not carried** (the user, 2026-12-29): a commit found again after a rebase (a linked one rewritten is linked again by hand); the
  paths a task plans to change; the branches a line was on before. **Not** the mark "also reached <folders>, beyond `i14#6`": item (6).
- **Later**: the row of "needs you" for a commit of no task. It would read every open line's commits for each read of the list; the
  data service is told when a line's code moves (machines.md section 5), so it could read them then alone.
- Work not committed is not shown: the user's answer of 2026-12-12 (machines.md, Q1).

### 2.15 What a task works from, and the gate that asks about it

The user, 2026-12-28: «task的input不是teamlead指定的吗»; «放什么task是teamlead决定的 不是Workriver强制的».

- **The teamlead names the versions a task works from**: `task add --input OUTPUT…`, replaced as a whole by `task edit
  --input` or emptied by `--no-input`, until the task starts or, a gate, waits. Any output of the intent, of any kind of task,
  the user's answers too, whatever became of it; at most 100 different ones, with what it is to change. `--after` is order and says nothing of what is read.
- **A changed document is its next version**: the teamlead names the version to change, `task add --revises OUTPUT…`, one of
  each document, replaced or emptied (`--no-revises`) as inputs are; the task reads it as an input. Its agent marks each text it
  hands in as the next version of one of them (`task deliver --of`) or leaves it a new document. «teamlead创建task的时候会指定input，会指定output吗»: only
  what to change, never what will come out. Two tasks may change one version: both are taken, v2 and v3, each "based on d1 v1";
  who changes what when is the teamlead's to arrange. The user's answer has no next version.
- **One delivery may hand in several documents** (`--outputs`), each a message of its own, numbered in their order; the first goes to the
  teamlead and says what came with it.
- **A title only shows**: «#3的设计者会不会自己给文档改个名字 导致版本出问题»: no; which document a text is comes from the id alone.
- **Nothing is worked out**: no earlier design is listed, no version takes another's place, and nothing is refused
  because a version is not the newest, a review found something or the user said no. That a newer version is there is shown.
- **A review names its subject**: `--reviews` a task, for its code, by commit; or an output, a document, which needs no commit.
- **A gate asks about its inputs**, of any number and kind. The panel, its history, `task show` and the message to
  the teamlead read the same rows: "The user confirmed d1 v2 in gate ID", or "did not confirm"; of a pick, "which asked about
  d1 v2". With the message comes the command that adds a task after the gate with the same inputs and the answer's own id. A
  gate with none is a plain question.
- **The agent is kept until the gate is answered**: while any gate not answered asks about something it handed in, no reminder
  says to close it. The discussion itself is an @ in its thread (item 2).
- **A blind worker** reads the words of the versions its task was given once it has started it, and is told of nothing else:
  no number, title, version or author, nor that there is a list.
- **The first task named in `--after` is the main one**, as now (`task_dep.main`): the flow draws the others dashed.
- **A gate put before a task**: `task add --kind gate --blocks TASK`, by the agent stuck on that task, or its teamlead. The task
  follows the gate from then on. The teamlead is told who is stuck and on what; the user's answer goes to the
  agent that waits, if it runs, else to the teamlead. Whoever put it may drop it. Never to an agent on a blind task.
  - Which task it was put before is a column of the gate's row (`task.blocks`), written when it is made and never changed.
    A gate that a task merely comes after has none, and its answer goes to the teamlead as ever.
  - It has nothing before it and takes the task's line, so it waits for the user in the next pass, whatever became of what the
    task comes after. It is never the task's main prerequisite. A decide gate may offer options (2.5), also on edit.
    It has no input when made or edited, and no gate is put before a gate.
  - It stops nothing: the task may go on, and be delivered. Several may stand before one task, each answered by itself.
  - **The answer** goes to the task's agent while the task is `todo` or `doing`; a stopped or closed agent does not count as
    there, and the teamlead's own task is the teamlead's. It is one message: the teamlead is told of the gate when it is put, and
    where to read the answer, and is sent none of its own. The answer is a numbered output, and is not written as an input of the task.
    The panel names whose message its state is of.
  - It may wait in the queue of an agent at work while the task goes to another or ends, so it, and the news that a gate was
    dropped, say to look first with `task show`: not its own any more, or over, the agent stops and tells the teamlead. Otherwise
    it goes on with the task, including when the answer is a pick.
  - **An answer the agent was not given** is told to the teamlead with the command that reads it: with the notice that the agent
    stopped, was closed or could not start, while it waits in the queue; in a notice of its own when it was given and
    failed or is not sure. An agent that starts again is given it all the same; one that takes the task over is not, and the teamlead passes it on.
    **With the teamlead closed too** the notice waits for the teamlead's next start, whose brief shows who stopped but no answer
    (chat.md 7: the stop itself is still not told). Until then the user sees "no teamlead" in "needs you", and in the gate's panel
    that its message was not delivered.
  - The teamlead and the user may drop it too. The agent that waits and the teamlead are told, but not the one who did it.
  - **The task ends first** (delivered, dropped): the gate stays, for what it asks may still be wanted. The teamlead is told with
    the delivery, or with the drop (its own: in what the command prints), and decides; an answer then goes to the teamlead.
    Which gates were left is written with the delivery (`task.counted`). A blind worker reads all of its task's thread, so of a
    blind task the user dropped the teamlead is told of the gates in the intent's channel.
- **Blind** also for `tests`, `design` and `research`: T6 and T6a, which make a blind review's worker, take those kinds too.

### 2.16 The line

**PRESENT, built.** The line is the present version's unit (section 1, 10), and `line` has back what the unit has. The rules stand in
page.md 5.1, data.md (`line`), permissions.md (T3, W41) and agents-cli.md:

| | |
|---|---|
| `purpose?` | One or two sentences on what it is for. `line add --purpose`, `line edit` |
| Where it stands | Worked out in the read by the present rule, for a line that is open: **in progress** (a task to do or under way, or none yet); **waiting** (a gate waits, a finding is open, or accepted with no task for it); **unreviewed** (everything delivered and decided, but no delivered review of a commit; tests, a merge gate and a review of a document are none; never of a spike): "done, not reviewed", which only informs; **ready** (the same with such a review): "can be merged", a spike "can be ended". Then merged (its merge's result), closed, dropped |
| Who ended it, when, why | `ended_by`, `ended_at`, `ended_why` (2.12): `line drop LINE --text WHY`; a closed line's words are its handoff |
| **The user ends a line** | **PRESENT**: the present page has "Close the unit…" with a reason. An action of its own, `line.drop`, since a close needs a handoff: the teamlead's in T3, the user's in W41; the reason; the teamlead is told. It does not merge the branch, and the dialog says so |

**On the page**: the line's entry in the key says where it stands, in place of "open". With a line
picked, a strip under the key has the title, the purpose, the branch and its base, who ended it, when and why, a closed line's handoff (3.4), and "End this line" at its right end.

**Not carried** (the user, 2026-12-29): that a line has been ready for more than 24 hours, told to the teamlead or in "needs you" (the page goes on
saying "can be merged"); the files that another open line changes too (git says so at the merge).

A line is not given what the user decided otherwise: a kind of its own (decision 131: «种类主要用于确认分支的前缀 应该是绑到unit上的», «行 spike也要，现在经常用»),
a line with no branch (2026-12-10: «所有的都必须挂在线上 不行吗», «可以»), a count of review rounds (decision 75: «去掉，自己数一下就知道的东西»).

## 3. The right column

### 3.1 A task's thread

Its head is **one line that names the task**: `i14#9 <title>`; a click on it shows the panel
if it was closed. Nothing else of the task is there. Then the messages and the box, as today;
the default recipient stays the teamlead, and the agent that did the task is picked or @'d.

A record in the conversation is **one line and a link**, as a merge request is today: who, what,
the task's name, "see the result". The line says what happened then, not the state now.

### 3.2 Every row

The 13 the ground document calls a record or an action, then the 7 it calls both. **USER**: the
detail is in the middle, and the right column is for conversation. Messages between agents are
folded (3.4). **The rest of each row is PROPOSED**: which thing counts as conversation, and whether a line of it stays.

| # | Thing | After this change | Mark |
|---|---|---|---|
| 1 | The thread's head: kind, state, line, agent, dependencies, models | The panel's head. The thread keeps the task's name in one line | PROPOSED |
| 2 | The evidence in the head | The panel, Output | PROPOSED |
| 3 | "A task was created" (the root) | In the channel: one line with a link (its replies hang under it). In the task's own thread: not drawn, since the head says it | PROPOSED |
| 4 | "Assigned to you" | Folded (3.4) | USER |
| 5 | Each finding | The panel, Output. No line of its own: the review's delivery line has the counts. Its message is no longer written (2.12) | PROPOSED |
| 6 | A gate answered (to the teamlead) | The panel, Output. The message is folded, one line when shown | USER (folded) |
| 7 | Merge request, merge result | Folded; one line and a link to the merges when shown. The project's merges have all of it | USER (folded) |
| 8 | An agent stopped, closed, restarted, out of quota | To an agent: folded. To the user (a manager's): one line, a link to the agent | PROPOSED: no change |
| 9 | An idle reminder | As today: folded | PROPOSED: no change |
| 10 | An intent abandoned or superseded | As today: folded, since it goes to the teamlead; one line when shown | PROPOSED: no change |
| 11 | A to-do started | As today: one line (decision 134) | PROPOSED: no change |
| 12 | An approval settled or expired; a question that cannot be shown | As today: on its card | PROPOSED: no change |
| 13 | "Needs you" | The column's second choice (decision 128); each row a link, no form in it (3.3) | USER |
| 14 | An approval request | **Stays a card in the conversation**: the agent asks a person and waits for the answer. The panel has the line of 2.2 | PROPOSED |
| 15 | A model's question | The same | PROPOSED |
| 16 | A denial, "approve one retry" | The same | PROPOSED |
| 17 | A gate | Text, additions, form, answers and evidence in the panel; the row in "needs you" is a link to it. In the thread one line, "gate `i14#8` is waiting for you", with a link and no buttons | PROPOSED |
| 18 | A delivery and its note | The output link in the panel, with a short note inline (2.7). The message goes to the teamlead: folded; when shown, one line: who delivered, for a review the counts by level, a link | USER (folded). For long notes see the user's change of 2026-12-28 (section 1) |
| 19 | A line's and a team's handoff | To the manager: folded; when shown, a card with its text. **Its text gets a place in the middle** (3.4) | USER (folded); PROPOSED (the place) |
| 20 | "What you sent did not get through" | As today, beside where it was sent (decision 127) | PROPOSED: no change |

An address or a link that names one of the messages no longer drawn (3) or folded still draws it,
as one line, as the switch's rule does today. What counts as read is untouched: none of them
is a message to the user.

### 3.3 "Needs you"

**USER** (section 1, 13), and **PRESENT**: a list of links. A row opens the thing where it is dealt with; **no form, no answer's button and no
draft is in the list.** Read in `main` (`attention/select.ts`, `Inbox.tsx`): no row there answers anything either but a
chore's "done". What an agent asks in its terminal is a row that opens a dialog with the question and its options, where it
is answered; so a request's card in the conversation is the same thing in the new place.

| Row | Present: opens | Here: opens |
|---|---|---|
| A gate that waits | Its task, picked | **Its page** (page.md 5.4), where it is answered; its node in the flow opens its panel, which has the same form |
| Findings that wait for the user (2.11): the review, the counts by level, how many have a suggestion | Its task, at the highest open finding | The review's node and panel, that finding unfolded |
| An agent's request (an approval, a model's question, a denial) | The dialog with its question; a button for its terminal | Its page (page.md 5.4), its card beside it in the conversation |
| A worker that stopped without delivering, when the reminder did not help or it is gone | Its task | Its task's node and panel |
| No manager runs and work is under way | The choice of a manager | By item (1), the intent's teamlead does not run: the intent's agents |
| A message to the user; an answer in a task's discussion | The conversation; the task | Its page, the message beside it in its place |
| A commit of no task (2.14) | Its node | Later (2.14): its node and panel |
| A line ready for long, or merged by a squash, with no manager running | The unit | **Not carried** (the user, 2026-12-29; 2.16): the line's entry says "can be merged", and its merge's result how |
| A chore | Unfolds, "done" | Item (2): a message to the user, or a gate |
| A machine past a threshold | The machines | Not of a task; not looked at here. The new version's rows of a machine cut off and an expired sign-in open the machine, as today |

- **The request's card** is the one built (page.md 8.3 to 8.5; mock, screens 11 and 12): in the thread of the task its agent is doing, in a
  channel when it has none. Two changes, PROPOSED: a settled card's line also names the agent and the command (today it says only
  "answered: accept"); and while an answer waits to be delivered the head no longer says "waiting" and the violet frame goes, for nothing is left for the user to do there.
- The rows stand in the present list's groups and order: stuck (requests, gates, stopped workers), teamleads, machines, to decide, messages. PROPOSED.
- The right column **stays on "needs you"** when a row opens something in the middle, so that several can be gone through. PROPOSED.
- "Pass" and "fail…" leave the gate's row, and with them "answered here": a gate's row that is settled says "no longer waits", as the
  others do. "Mark read" on a message stays as it is. That the open list changes only by the reader's act stays too (page.md 7.2).
- See page.md 7.2 for the list of rows and their destinations.

### 3.4 Messages to agents

**USER** (section 1, 12), for its reason: what a teamlead or a manager writes to a worker is long, and out of place in
a conversation the user reads. **Where such a text is read is the panel's Input**: what the task asks and its
additions, cut with "Show more".

**The rule**: a message is folded when its recipient is an agent (`agent:<id>`, `manager`, `teamlead`) and its author is
not the user. That is today's rule without "its author is workriver". So "assigned to you", a merge request and its
result, which an agent signs, fall under it with no exception for a kind of record.

**Always shown**: what the user wrote; what is to the user; what has no recipient: a request that waits, a gate that waits, a task
made, a to-do started, and an agent's words to nobody.

**One switch**, today's, in the same place, remembered as today for the whole browser, off at first. A second one beside it
was turned down: nobody has a use for workriver's notices to agents without what the agents said. The switch reads:

| | Off | On |
|---|---|---|
| en | Folded: agent → agent, workriver → agent | Shown: agent → agent, workriver → agent |
| zh-CN | 已收起 agent 之间、workriver 发给 agent 的消息 | 显示 agent 之间、workriver 发给 agent 的消息 |
| ja | 折りたたみ中：agent→agent、workriver→agent | 表示中：agent→agent、workriver→agent |

Its tip: "What you write, and what is written to you, is always shown."

**What shows that something is folded.** Today nothing in the list does: the switch says "hidden", without a count. With
this rule a task's thread can be folded whole and would look empty. So, PROPOSED: **each run of folded messages is one
quiet line, "2 folded"**, where they are. A press shows that run, here and now; the switch keeps its choice. The count is of
the messages read; a run that reaches the end of what is read says "2+". The line has one height whatever its count,
so nothing moves when a message joins it. It is no message: it is not unread, and has no address.

**A thread's root.** The open thread's root is shown, as today. In a channel, a folded message with replies stays visible
today, so that its thread can be reached. Between agents that would bring most of them back. So it stays only when a
reply of its thread is itself shown (by the user, to the user, or to nobody): `replies_shown` beside `replies`, counted by the same
rule in the same read. A task's root has no recipient and is always there.

**A jump** to a folded message ("needs you", a link, an address) shows it, without changing the switch, as today.

**What does not depend on the switch**: "needs you", the panel, what is unread (only messages to the user are), and
what is delivered to whom.

**Is anything the user must read only in a folded message?** Checked against section 6 and chat.md's table of notices:

| Folded | Also |
|---|---|
| What a task asks; its additions; who it is assigned to | The panel |
| A delivery, findings, a gate's answer, a drop, the user's own decisions as told to the teamlead | The panel |
| A merge request and its result | The project's merges; the line |
| An agent stopped, closed, out of quota; reminders | The agent's page; the node; "needs you" when it is the user's to act on |
| **A line's and a team's handoff** | **Nowhere**, but for a closed spike's in the line key. So the strip of a closed line (2.16) has its handoff, cut with "Show more", and a finished team's stands under the intent's goal the same way. Both read the message their row names |
| **A teamlead's words to a worker that are neither the task's text nor an addition; a worker's questions and reports; what the manager and a teamlead say to each other** | **Nowhere.** This is the conversation itself; the user opens it with one press. The guides say what may not be left there: what changes the task is `task note`, what the user has to know is written to the user |

## 4. What the API must add

For the panel on today's record (steps 1 to 4), but for what 2.4 says, all of it is stored already: no schema change, no new
route, no new right. `{at}` is the row's
`created_at` as text, as `GateNeed.since` is.

| Where | Field | Source |
|---|---|---|
| `Note` | `at` | `note.created_at` |
| `Finding` | `leads_to`: the ids of the tasks it caused | One read for all of the review's findings by `task_cause`; their numbers and states are in the intent's flow, which the page has |
| `GateAnswer` | `at` | `gate_answer.created_at` |
| `GET /api/tasks/{id}` | `cause_finding`: the whole `Finding`, beside `cause` | `WorkStore::finding`, in the same view. Read by `show_finding` on its own review, so by that review's rights; left out where that answers "not here" (a blind reader). For every kind. Put in `views::TaskParts` as `answers` is, so that a conversation's cards do not each read one |
| `GET /api/tasks/{id}` | `names`, beside `task`: the names of the ids in its text, notes, short delivery, findings and their decisions, the cause, and a gate's answers | `views::names::of_texts`, one batch in the same view, as a conversation's page has it. An id of something the reader may not read is "not here"; a blind reader gets no names, only the ids (R8) |
| `GateAnswer`, `Evidence`, `Finding`, `Note`, the task | With the record's steps: `files`, `option`; `files`, `outcome`; `files`, `impact`, `places`, `suggestion`, `notes`; `files`; `delivery_files`, `options`, `subkind`, `plans` | One read of files for the task (2.6); one of additions to its findings; the rest its own rows |
| The task, `Finding`, the line | The columns of 2.12, each with its step | The rows themselves: no further read |
| `Finding` | `name` (`P3-1`) | Counted in the read |
| A channel's message | `replies_shown`: how many replies 3.4 does not fold | The count of `replies`, with 3.4's rule on author and recipient |
| `needs` | A stopped worker's task and since when; an intent whose teamlead does not run | The reminders sent (`reminder`) and the agents' rows, in the same read. With step 4 |

Added fields only: the CLI's structs pass over what they do not name.

## 5. What is carried from the present version

The earlier text of this section said "written anew" of most parts, for a reason that no longer held once the present version became the
specification: units, commits, drafts and drops come back. It was checked again, by doing it: in a scratch copy, not committed, the
present panel was copied into `next/`, cut, and fed from `GET /api/tasks/{id}` through an adapter. It compiled; 18 of
the present test cases, kept or trimmed, and 3 new ones through the adapter passed (unit tests only: it was not looked at in a browser).

**Carried means copied and adapted, never imported**: the old page's folders are removed (page.md 21.4). What is kept
(`ui/`, `lib/`, `content/`, `agents/Mark`) is used where it is.

### 5.1 The page's components

"Kept" is the lines of `main` that stand word for word in the scratch copy.

| Present, lines | Verdict | Kept | What is cut or changed, and why |
|---|---|---|---|
| `work/TaskDetail.tsx` 340 | **Carried, parts cut** | 220 | One component draws all three kinds. Cut: the terminal (its answers, its button, "Waiting"), questions and discussion, "ask the manager" (item 2); the template's step (item 4); "Run", "also reached" (item 6); work not committed. New in it: the ✕, the line of a waiting request |
| `work/Findings.tsx` 261 | **Carried, parts cut** | 195 | Cut: its own scroll area; the message's way to a terminal. Changed: who decided, and what it led to, in words (2.3) |
| `work/GateForm.tsx` 210 | **Carried, parts cut** | 154 | Cut: the itemised findings (item 6). Changed: "Problem" needs the note. The undo lives in the present shell (`app/App.tsx`, `api/actions.ts`), about 65 lines more to carry |
| `work/types.ts` 295 | **Carried, parts cut** | 203 | The shapes the components read; the adapter makes them |
| `work/select.ts` 133, `drafts.ts` 58, `actions.ts` 26, `Nodes.tsx` 182 | **Carried, parts cut** | 131 | Of `Nodes.tsx` only the glyph and the name: the flow is built already |
| `planning/Close.tsx` 75 | **Carried whole** | about 65 | One call and the words |
| `attention/Backlog.tsx` 171 | **Carried, parts cut** | about 110 | Cut: findings with no task, the choice of an intent |
| `content/choice/` | **Used where it is** | | A few lines make its shape from `task.options` |
| `work/GateSteps.tsx`, `growth.ts`, `conversations/Discussion.tsx` | **Not carried** | | Items 4, 6, 2 |
| `attention/Inbox.tsx` 244 | **Not carried** | | "Needs you" is built in `next/`, from other sources; its rows change (3.3) |

**What the carrying needs.** One pure file, `intents/detail/shapes.ts` (49 lines in the scratch copy for today's record, about 90 at the end): the task as
the service answers it, made into the present `Task`. Then five things the scratch copy did not do: the text's ids as chips through
`next/app/MarkdownView`; files through `next/attachments/Files`; the acts through `next/api/`; the long
delivery note opened from its output link; and the words, which go from the present dictionaries into `next`'s in the three languages, "manager"
become "teamlead" (about 270 lines, copied, not in the numbers of section 9).

**The other side of it**: carrying does not make the panel smaller. The components are longer than what this file had planned to write.
What gets smaller is what has to be invented and judged.

### 5.2 The rules

`workriver-core/src/work/` and `planning/` are functions over one state built from events; the new store is rows changed in
transactions. **The conditions, the words of a refusal and the order of the checks are taken one for one. The code's shape is not**, so these
lines count as new in section 9, and as known.

| | |
|---|---|
| Nearly as code | `progress` of a unit; the texts of the messages about a decision and a batch |
| **The present rule, written again** | The four decisions and who may make them; put off, together, dropped; a drop with its reason; additions; a corrected delivery; options and what may follow them; kinds and which may have findings; a gate put before a task |
| **To be thought out for the new model** | Files on a record and who may read them; the user's rows of the permissions beside the teamlead's; a commit read through the mirror; what the right column folds |

### 5.3 The tests

| | |
|---|---|
| **As they are**, on the carried component | `Added.test`, `TaskDetail.test`, `GateForm.test`, `Close.test`: about 510 lines, trimmed by what is cut |
| **As cases**: the same inputs and outcomes against the new store | `work/tests.rs` (a drop, additions, corrections, a review of an earlier delivery, put off, findings that grow, a choice gate, a gate put before a task), the service's tests of the same acts, a unit's progress |
| **Not** | Replay of events, templates, workspaces and seats, terminals, a unit's machine |

**A step is done when its carried cases pass**; a case left out is named with the item of the list that takes it out.

Gone from `next/` at the end: `chat/TaskHead.tsx`, the gate's and the finding's card, the
delivery card's note.

## 6. Every fact and act of the present version

Read in `main`: the enums and structs of `workriver-core/src/work/` and `planning/`, `task show` and `board`,
the task panel, the unit's head, the backlog, and `docs/security.md` ("What only you can do"). **One row each;
every value of the present enums has one.** Three states and no fourth:

- **same**: in the new version today, wherever it is drawn;
- **step N**: restored by that step of section 9;
- **item k**: differs by that item of the list at the top; **the user's word**: differs by something else the user
  said, quoted.

**What a task is**

| Present | New | |
|---|---|---|
| Number, title, text; its own address, a button that copies it | step 1 | held already; the panel draws them |
| Kinds: implement, review, gate, research | same |  |
| Kinds: tests, design | step 5 |  |
| Reviewer: code, security, architecture | step 5 |  |
| Gate: manual deploy, manual test, confirm design | step 5 |  |
| States: to do, under way, done, no longer needed; a gate: waiting | same |  |
| Its agent; the harness and model it ran | same |  |
| Who made it; when it was made, started, delivered | step 5 | `task.made_by`, `created_at`, `started_at`, `delivered_at` |
| Blind: a review | same |  |
| Blind: tests, design, research | step 5 |  |
| What it comes after | same |  |
| The main one it comes after; the others dashed | step 13 |  |
| The finding that caused it | step 1 |  |
| Several findings, of several reviews | step 9 |  |
| Paths it plans to change | **Not carried** | the user, 2026-12-29 (2.14) |
| Commands to run, with copy | same | in code blocks of the text (decision 150) |
| The machine, repository, branch and base it is done on | same |  |
| The template step it is | item (4) |  |
| Agent stopped without delivering: said, reminded, then the teamlead told | step 1 | the reminders are there; the panel says "idle since" |

**Added to what it asks**

| Present | New | |
|---|---|---|
| By the teamlead: the text, who | step 1 |  |
| When | step 1 |  |
| Pictures and files | step 8 | with the additions; the storage and the read are step 7's |
| By you ("You added to what it asks") | step 10 |  |
| The agent at work on it is told | step 10 |  |
| What was asked is never rewritten under an agent at work | step 10 |  |

**What came of it**

| Present | New | |
|---|---|---|
| The delivery note | step 1 | held already; it moves to the panel |
| Files with the delivery | step 7 |  |
| Checks: the command and its result | same |  |
| Checks: passed or failed | step 6 |  |
| A file with a check | step 7 |  |
| "No tests were run" | step 1 |  |
| Its commits: subject, files, lines | step 14 |  |
| A commit linked by hand, by you or an agent; one of no task | step 14 |  |
| After a rebase: found again, or "not on the current branch" | **Not carried** | the user, 2026-12-29 (2.14) |
| "Also reached …, beyond …", also on the node | item (6) | «新版现在不要这个 任务扩大了的 计算了» (2026-12-26) |
| Work not committed yet | the user's word | 2026-12-12: committed code only until after the cutover (machines.md Q1) |
| Corrected after delivery, and marked "corrected <time>" | **Not carried** (2.13) |  |
| A review that read the earlier text is marked | **Not carried**: it names the version it read, and a newer one is shown beside it (2.15) |  |

**A gate**

| Present | New | |
|---|---|---|
| What it asks; it waits only when what it follows is delivered | same |  |
| Answer: done, problem (which needs words) | same |  |
| A note with "done" | step 3 |  |
| Pictures and files in the answer | step 3 |  |
| What was answered, when, and whether it reached the agent | step 3 |  |
| Undo within three seconds; copy the message that is sent | step 3 |  |
| Options to pick, "Other", some asking for a note | step 11 | same; the record's form differs (2.5) |
| Nothing is put after a question until it is answered | step 11 | same |
| Which versions it asks about; "you confirmed the design …" to the teamlead, with what comes next | step 13 |  |
| Put before a task that is stuck; the answer goes to the agent that waits | step 13 |  |
| A list of what the template did, left out, did not do | item (4) |  |
| "Problem" as itemised findings | item (6) |  |
| "Run" beside a command | item (6) |  |

**A review**

| Present | New | |
|---|---|---|
| What it reviewed: the task | step 2 |  |
| The paths of what it reviewed | step 14 |  |
| Findings by level, with counts, folded | step 2 |  |
| Only a review reports findings | same |  |
| Tests report findings too | step 5 |  |

**A finding**

| Present | New | |
|---|---|---|
| Its number, level P1 to P3, the problem | same |  |
| If left; where; suggestion and why | step 8 |  |
| Its number in Jira, Linear or GitHub | step 8 |  |
| Pictures and files | step 7 |  |
| Added to it later, by its reviewer or the teamlead; who and when | step 8 |  |
| Added to it later, by you | step 10 |  |
| Decision: accept, reject, defer | item (1) | the teamlead, in the manager's place (item 1) |
| Decision: revise (fix it as the note says) | step 8 |  |
| Who decided, when, with what note | step 9 | `finding.decided_by`, `decided_at`, `decided_note` |
| Earlier decisions | step 9 | `finding.decided_before`: the one before, not all («按加列»; section 11) |
| The tasks it led to, with their states | step 2 |  |
| Later states: scheduled, done, dropped | step 9 |  |

**What you do**

| Present | New | |
|---|---|---|
| Answer a gate | same |  |
| Decide a finding; change the teamlead's decision | step 9 |  |
| No teamlead running: findings fall to you | step 9 |  |
| Say, per intent, that you decide its findings | step 9 |  |
| Deferred findings: have several done together, or drop them with a reason | step 9 | in the project's to-dos: «合并成待办吧» (decision 129) |
| Undo a decision within three seconds | step 9 |  |
| Mark a task no longer needed, with a reason | step 10 | `task.dropped_by`, `dropped_at`, `dropped_why` |
| End a unit, with a reason | step 15 |  |
| Ask the agent about a result, discuss a design, "draft conclusion", ask the manager | item (2) | write in the task's thread, @ the agent or the teamlead |
| See and answer an agent's terminal | item (2) | its request is a card in the conversation |
| Do a chore an agent asked for | item (2) | the agent asks you in the conversation, or opens a gate |
| Make tasks and units by command in your own terminal | the user's word | no command line is yours: «不需要现在的token了»; tell the teamlead |

**What an agent does and reads**

| Present | New | |
|---|---|---|
| Make, assign and order tasks | item (1) |  |
| Start, deliver, add a check | same |  |
| Drop a task, with a reason, which is kept | step 10 | the same columns |
| Read its task: what is asked, additions, causes, checks, findings | same | what a step brings back is printed by that step |
| See the versions it was given | step 13 |  |
| The agent of a design is kept until its gate is answered | step 13 |  |
| The teamlead is told of a delivery: findings by level, checks passed and failed | step 6 |  |
| Fill a template's steps | item (4) |  |

**What "needs you" lists**

| Present | New | |
|---|---|---|
| Every row a link to where the thing is dealt with; a gate's to its node | step 3 | «这个还和现行版一样 做成跳转到task节点的链接» |
| A worker that stopped without delivering | step 4 |  |
| No manager running while work is under way | step 4 | the intent's teamlead |

**A unit, which is the line**

| Present | New | |
|---|---|---|
| Title, repository, branch, base | same |  |
| What it is for | step 15 |  |
| Its kind: code, spike | same | the branch's prefix says it: «种类主要用于确认分支的前缀», «行 spike也要» |
| Research with no branch | on a line with a branch, as every task | 2026-12-10: «所有的都必须挂在线上 不行吗» |
| In progress, waiting, can be merged, can be ended | step 15 |  |
| Merged, by a squash too | same | the merge's result records how |
| Ended: by whom, when, why | step 15 | `line.ended_by`, `ended_at`, `ended_why` |
| Ready for a day and not merged: said | **Not carried** | the user, 2026-12-29 (2.16) |
| The branches it was on before | **Not carried** | the user, 2026-12-29 (2.14) |
| Files another open unit changes too | **Not carried** | the user, 2026-12-29 (2.16) |
| More work reopens an ended one | same |  |
| A machine of its own | the user's word | «这个定过 1个intent都在1个机器上» (2026-12-26): a team as a whole is on one machine |
| How many rounds of review | the user's word | decision 75: «去掉，自己数一下就知道的东西» |
| The template it was made from | item (4) |  |
| A conversation about the unit as a whole | item (2) | the intent's channel |

Not in the table, as no fact of a task, a finding or a unit: findings handed in from outside workriver with no task
(`finding add`), which are to-dos now (decision 129); a project's statistics.

## 7. The spec, rewritten

### 7.1 page.md

**3.2, the rule.** Its first sentence stays: a thing's whole content is in one place. Added
after it: "**A task's record is in the middle, what is said about it is on the right.** The
right column is where agents talk with agents and with people (the user, 2026-12-26); a record
appears there as one line with a link. A request an agent waits on (an approval, a question, a
denial) is talk: its card is its one place." In the table:

| Thing | Its one place | References elsewhere |
|---|---|---|
| A task: its facts, its text and the notes added to it, its delivery note, evidence and findings; a gate's text, additions and answers | Its panel, under the flow (middle, section 5.1a) | Its node; its chip; its thread's head (its name); one line in a conversation for its making, its delivery, a gate's waiting; a gate's row in "needs you", a link |
| An approval, a question the harness waits on, a denial | Its card, where it was posted: the thread of the task its agent was doing, else the channel (right) | A row of "needs you"; one line on the panel of the task its agent is doing |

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
| 3.3 | `?task=`: the flow, the node picked, its panel and its thread; `talk=channel` added |
| 3.4, a task's row | "its thread open" becomes "its panel and its thread open" |
| 7.1, "A task's thread" | Section 3.1 of this file; the output link and short note belong in 5.1a; the root is not drawn in its own thread |
| 7.1, the switch; 8.1's first paragraph | 3.4: the author is anyone but the user, no longer workriver alone; the folded line; a root stays when a reply of it is shown. "The record kind has no part in this choice" stands |
| 8, first paragraph; 8.1's rows of a task made, a delivery, a finding | A gate is answered in its panel; one line each, a finding none |
| 8.2 | Moves to 5.1a as the gate's Input and Output, with 2.4; its rules (150, every answer listed, a dropped predecessor) unchanged |
| 10, W26 | Where: "its panel" |
| 13 | Esc's order; below 960 px a node opens its panel in "work" |
| 5.1, a node | The kind's name after the number; "No tests were run"; a commit of no task has a node |
| 5.1, the line key | Where a line stands; the strip of a picked line with "End this line" (2.16) |
| 7.2 | 3.3 of this file: each row a link; "pass" / "fail…" and "answered here" go; the present version's other rows |
| 10 | The user's acts of 2.9 to 2.11, 2.14 and 2.16, with three seconds to undo an answer and a decision |
| The to-dos' section | The group "Put off" (2.11) |
| 14.2 | The answer to a gate takes files as a post does, within the same budget |
| 14.1, `tasks/{id}` and `needs` | Read by the panel; the fields of section 4 |
| 15, item 5 | One read beside item 4’s. Read a long note on opening its output link |

### 7.2 chat.md

Section 6's table and section 7's rule, "every notice is a message with an @", **stand as they
are** but for one row: a finding is no longer written as a message, since it is a notice to nobody and its row has it (2.12). New rows, each to the teamlead: the user decided a finding, dropped a task, ended a
line, wants put-off findings done. Three sentences change about drawing: section 1's "A task's text, its worker's questions, its delivery, its findings
are replies there" loses its text and findings as seen on the page ("the messages of its
making and delivery are in its thread, its findings are not messages; the page draws them as one line or not at
all, page.md 8.1"); section 7's "The page draws it as a card" becomes "The page draws it by
page.md 8"; section 9's last paragraph names `assigned` with the folded ones. wire.md 4's
"a thread's head" becomes "the panel's chips".

### 7.3 The other files

| File | What changes |
|---|---|
| data.md | `task`: `kind` of six, `subkind?` (a name, 8), `options?`; `cause` goes; `result` `done` / `problem` / `answered`. New: the columns of 2.12; `task_cause`, `commit_link`. `task_dep.main`. `gate_answer`: `message_id?`, `option?`. `evidence`: `outcome?`, `replaced_by?`; "no column is kept for it now" goes. `finding`: `impact`, `places`, `external?`, `suggestion?`, `suggestion_why?`, the states `revised`, `scheduled`, `done`, `dropped`, `replaced`; `fix_task_id` goes. `note`: `finding_id?`, `by` (the user or an agent). `attachment`: `owner`, `owner_id`. `intent.findings`. `line.purpose?` |
| inputs.md 2.2 | The three results, the note, the option, the files |
| permissions.md | T2, T3 (purpose; a reason), T5 (kinds, causes, `--blocks` by the agent that is stuck; edited only before the start; options only before the gate waits), T6 and T6a (blind kinds), T7 (a reason), T9 and T10 (files, `outcome`), T11 (a reason, `revise`), T20 (owners), a row for `finding note` and for `commit link`. **The user's rows**: decide a finding, drop a task, add to a task or a finding, end a line, link a commit, `intent.findings`, put-off findings together or dropped. W26 (option), R16 ("whoever may read the record it belongs to") |
| agents-cli.md 2.2, 2.4 | `task add`, `task edit`, `task drop`, `task deliver`, `task evidence`, `task note`, `finding decide`, `finding note`, `finding drop`, `commit link`, `commit unlink`, `line add`, `line drop` |
| runtime.md section 6 | The worker of a design whose gate is not answered |
| machines.md section 6 | The other owners' files |
| README.md, code.md | The term "task"; the template library is "after the cutover", as the user put it, not "not in the new model". README 5.3 (the line is the unit), 5.5 (the user decides too), limit 15 ("There is no history of a row") stands: the rows say who, when and why the last time |
| `guides/` | What changes a task is `task note`, what the user has to know is written to the user: the user does not see what agents write to each other (3.4). `plan.md`: the kinds and when to use each, options and that a pick is no go-ahead, a design's gate, `--blocks`, the four decisions and that the user may change one. `review.md`: the reviewers. `task.md`: `--passed` / `--failed`, `--attach`, the findings' JSON, `--amend`, the optional `Task:` trailer, which files an agent can open (2.4). `merge.md`: "wait for the user to pass the gate" becomes "to answer the gate done" |

## 8. The kinds of task

**USER**: basically the same as the present version, fixed in code. The four kinds of today came
from the first draft's data table and were never put to the user.

**Later, the user (2026-12-26)**: «理想是 种类在代码里，再分能用外部定义»; when: «切换之后做，这个和切换之后的渐进式能力是类似的». So now
the kinds and the sub-kinds are both in code. After the cutover the sub-kinds may be defined from outside; that is
not designed here.

| | Values, as the present version's | `task add` |
|---|---|---|
| `kind` | `implement`, `review`, `tests`, `gate`, `design`, `research` | `--kind` |
| `reviewer`, of a review | `code-review` (when none is given), `security-review`, `architecture-review` | `--reviewer` |
| `gate`, of a gate | `deploy`, `test`, `decide`, `merge` (with the commit it asks about: README 5.6); needed | `--gate` |

**Stored** as `task.kind` and one column, `subkind?`: the reviewer or the gate's kind **as its name**, a text that
`work` checks against the list in code for that kind. No closed column: no `CHECK` with the values in the
schema, so that a longer list later needs no change of data. That is the one thing done now for later. Set at
`task add` and not edited. `kind = 'gate'` and `'review'` in the queries and the partial index stay
as they are. **On the wire** the same strings, `subkind` absent where it does not apply, in the
task and in `GateNeed`. `kind` stays a string: a command line of an earlier build prints `design` as
it prints `research`, and cannot make one. It sends `--kind gate` without a kind of gate and is
refused with the four.

What makes the later step small, read in `main`: no rule reads a review's sub-kind (there is only the default,
`work/tasks.rs`), and none reads a gate's `deploy` or `test`. Only `decide` carries rules (options, its tie to a design, its
messages), and `merge` (README 5.6): they stay in code. A name defined outside only adds a name under a kind, so it never makes a gate of
something else.

**Shown** in the present words and icons, from the page's dictionaries in three languages: a review
by its reviewer ("Architecture review", the eye), a gate by its kind ("Manual deploy", "Manual
test", "Confirm design", each its icon; "Decision" with options), the rest by their kind; in the
panel's head, on the node after its number, and in the row of "needs you".

### 8.1 The rules they carry in the present version

Read in `main` (`workriver-core/src/work/`, `conversations/questions.rs`,
`server/delivery/messages.rs`). All are **carried over**, but those the list at the top takes out.

| Present rule | Here |
|---|---|
| Only a review has a reviewer, `code-review` when not said; only a gate has a gate's kind, and it must be said | **Carried over** |
| Findings are delivered by a review or a `tests` task only | **Carried over**: `tests` may have findings and needs no commit. A line's open findings and a merge request's list count them |
| A cause is a finding of a review or of tests; never of implement, design, research | **Follows** from the row above |
| Options only on a `decide` gate; nothing is added after it until it is answered | **Carried over** (2.5) |
| A choice is refused on a gate that confirms a design | **Not carried**: a gate that asks about any version may offer options (2.15) |
| A design's and a research's delivery needs a note | **Holds already**: every delivery does |
| A document handed in under the wrong number is put right | **Not carried** (the user: «先不做»): the teamlead adds a task that changes the right document, and the text is handed in again |
| "No tests were run" is said of delivered `implement` work without a check, not of a design or research | **Carried over** (2.3) |
| Which design a `decide` gate asks about, through the reviews between; which revision stands in a design's place | **Not carried**: the teamlead names the versions (2.15) |
| After a `decide` gate the message says "confirmed the design" and what to do next | **Carried over** (2.15), by the numbers of what it asked about |
| The agent of a design or research is kept until its gate is answered | **Carried over** (2.15) |
| A design or research is discussed with its agent, in a box of its own, until its gate is answered | **Item (2)**: an @ in the task's thread |
| A later task is shown the notes of the designs and research before it | **Not carried**: it is given what the teamlead names (2.15) |
| `--blind` also for `tests`, `design` and `research` | **Carried over** (2.15) |
| A gate may stand before a task as its blocker (`--blocks`) | **Carried over** (2.15) |
| A research unit takes no implement and no tests | **No unit of that kind**: every line has a branch (the user, 2026-12-10; 2.16), so there is nothing to refuse them on |
| A template step's kind cannot be changed; rounds and order of the steps | **Item (4)**: after the cutover |

A merge request lists `implement` as its implementation, as today; `design` and `research` are not
listed; `tests` stands beside the reviews, in a row of its own, and is none: a commit only tests ran on is
"not reviewed".

**A node** is 168 px wide. A review has its reviewer's short word there ("Code", "Sec.", "Arch."; 代码, 安全, 架构; コード,
安全, 構造), never cut, and the whole name on hover and on focus and for a screen reader. "blind" is in the node's last
line, beside the branch: measured with `i1234#567` and an agent's mark, the first line has room for one of the two words.

**Where this differs from the present version, knowingly:**

| Present | Here | Why |
|---|---|---|
| What was designed and found before a task is listed with it | The versions the teamlead gave it, and the command that lists the rest | The user: what a task works from is the teamlead's to say (2.15) |
| A revision takes the design's place wherever that is shown; a finding or a gate says which design is revised | Nothing takes another's place: a newer version is shown beside the one that was given | The same |
| What a gate asks about is worked out from the tasks before it, at each look | The versions it was given, fixed once it waits | An answer is of what the user was shown |
| `task add` without a kind is `implement`, without a text its title is the text; `--after` is needed once a unit has a task, unless a cause names one | Kind, title and text are said; `--after` may be left out | Already so before the kinds. A kind left out would silently make work that changes code; a task that follows nothing is common in an intent with several lines |
| A question's options are an A2UI surface with its write rule | A list of `{id, label, needs_note}` (2.5) | Nothing else here draws A2UI, and what is shown and picked is the same |
| Research may deliver a file and no note | Every delivery has a note | The next worker is shown the note |
| T9 says a wrong finding first, and has words of its own for a design's and a research's empty note | The empty note first, in one sentence for all kinds | Only which of several errors is said first; everything is checked before anything is written |
| A gate after an answered gate waits | **The same** (X17 took only delivered predecessors until this was compared) | A gate that never asks stops the work behind it and says nothing |

**What a review names** goes by its subject (T9): of a task's code, or with no subject said, the full id of the commit it
read; of an output, no commit, and one given is refused: that version is what it read, and stays to be read. A review of a
document and code together has the task as its subject and the document as an input.

## 9. Steps

Each can be merged and shown, and takes a thing out of the right column only when it is in the
middle. Lines are estimates. **Carried**: copied from `main` and adapted. **New**: written; "known" is the part of the new that writes a present
rule, or a present test's case, again (5.2, 5.3).

| # | Step | Product: carried | new | known of it | Tests: carried | new | cases of it |
|---|---|---|---|---|---|---|---|
| | **The panel, on today's record** | | | | | | |
| 1 | Panel: implement and research | 500 | 560 | 0 | 140 | 430 | 0 |
| 2 | Panel: review | 195 | 130 | 0 | 30 | 200 | 0 |
| 3 | Panel: gate, with note, pictures and undo | 220 | 240 | 0 | 160 | 260 | 0 |
| 4 | The right column: messages between agents folded, "needs you", what is left | 0 | 180 | 0 | 0 | 220 | 0 |
| | **The record brought back**: each with its table, command, rule, guide and row of the panel | | | | | | |
| 5 | Kinds; blind for tests, design, research; who made a task, when it started and was delivered | 20 | 380 | 260 | 0 | 370 | 120 |
| 6 | Checks passed or failed | 0 | 50 | 30 | 0 | 45 | 10 |
| 7 | Files | 0 | 330 | 130 | 0 | 310 | 30 |
| 8 | A finding's fields, additions, "revise" | 20 | 330 | 290 | 0 | 330 | 150 |
| 9 | The user decides; several causes; "Put off" | 170 | 430 | 330 | 0 | 520 | 200 |
| 10 | Drop with a reason; the user drops and adds | 75 | 290 | 230 | 90 | 270 | 170 |
| 11 | Options | 0 | 210 | 160 | 0 | 200 | 120 |
| 12 | A delivery corrected afterwards | 0 | 260 | 210 | 0 | 290 | 170 |
| 13 | Designs and their gates | 140 | 280 | 220 | 0 | 420 | 230 |
| 14 | Commits | 90 | 280 | 130 | 0 | 330 | 120 |
| 15 | The line; handoffs in the middle | 110 | 390 | 240 | 90 | 370 | 120 |
| | **All** | **1,540** | **4,340** | **2,230** | **510** | **4,565** | **1,440** |

**In a sentence: of about 5,900 lines, about 1,500 are moved, about 2,200 write a known rule again, and about 2,100 are
new work**: the split and the addresses, the right column, the service's reads and tables, files on records and their rights, commits
through the mirror. The tests are about 5,100, of which 500 are moved and 1,400 are known cases.

How sure: "carried" is counted for the panel's components (5.1) and read off the sizes of the present functions for the rest;
"known" is a judgment, step by step.

**What carrying does to the order: little.** One component draws all three kinds, so a review's findings could arrive with step 1; step 2 is small now and
may be joined to it. They stay apart, so that the user can look at the smallest thing first. The gate's form cannot come before the route takes a note and files (step 3).

1. The split, the address (`talk=channel`, a task means flow), Esc, narrow width; head with the waiting request, Input, Output;
   **evidence and cause for every kind**; the API's `at` on notes, `cause_finding`, `names`. The thread's head
   becomes one line and the delivery one line, for these kinds. A review and a gate open the panel with head, Input
   (**a teamlead's addition to a gate is drawn nowhere today, so it does not wait**) and evidence, their thread as it is.
2. Findings as 2.3 draws them, with the fields there are; a cause's link landing on its finding, `leads_to`, `name`;
   the finding cards and the review's delivery card go.
3. 2.4: the form, what is written kept by task, undo; a gate's row in "needs you" a link; the results'
   words, the column, the route's body and budget, `at`; the gate card goes.
4. 3.4: the rule, the folded line, `replies_shown`; "needs you": the stopped worker, the teamlead that does not run; the root not drawn in its thread; `TaskHead` and unused words deleted (about 250 lines).
5. Section 8, blind, and three columns of 2.12. 6. 2.8. 7. 2.6. 8. 2.9 and `revise`. 9. The rest of 2.11. 10. 2.10, and the user's
   additions and no rewriting (2.9). 11. 2.5. 12. The text (2.13 is not carried). 13. 2.15. 14. 2.14. 15. 2.16.

**Order.** Steps 1 to 4 need nothing of the others and come first; the user can look after 1, and 3 brings the
field the user missed. 9 after 8, 8 after 7 (its JSON names files), 11 and 13 after 3 and 5, 15 after 14 (shared files).
14 needs the mirror's reading of a line's commits. 5, 10, 11 and 12 change the `task` table's writes and do not run
side by side. Each step writes its own columns of 2.12. Until its step a row is drawn without what is not there.

**A store made before a step is not kept.** Until the first release a table's shape is changed in place and an
earlier store is refused and made again (data.md section 5, the user's decision of 2026-12-09). So there is no
migration and no case for old rows. The second version of this file said the opposite; that was wrong.

The third version said about 6,200 and 5,500, with the trail (320 and 330) and without saying what is carried.
Still estimates: a third more would not surprise. **Each step puts its part into the
spec; this file is removed by whichever lands last.**

**Tests.**

- Unit (vitest), the panel: each kind in each state, with and without notes, evidence, findings;
  **a gate with evidence, notes and an accepted cause; a review with no reviewed task**; a long
  note read on opening the output link, and its failed read; a text cut and opened. The waiting line: a delivered
  task whose worker is blocked on another says nothing; a request in a channel; a blind
  reviewer's.
- Unit, a finding's row: each state's words, marks and strike; two tasks led to, one dropped; the
  chevron's box and the text's left edge the same folded and unfolded (page test); a review whose
  teamlead has changed since says the role.
- Unit, the gate's form: each kind's words (page.md 5.1a), the first result with and without
  a note and the second refused without one for gates without options, files
  pasted, removed, too many; the panel closed and opened again keeps what was written; a double press: one POST;
  a refused answer keeps note and files.
- Unit, "needs you": what each row opens (3.3's table); no field and no answer's button in the list; a gate settled says "no longer waits".
- Unit, the right column: the one-line records, the rule of 3.4 for each author and each recipient, a run's line and its count, one at the end of what is read, a run
  opened, a root whose only shown reply is the user's; the address's new
  forms, both ways.
- Rust: the new fields; `cause_finding` and `names` absent for a blind reader; **an id of another
  intent named, one the reader may not read "not here"**; `done` with a note; an answer's files
  readable by the teamlead, in one unit with the answer, none for a refused one; the budget.
- Rust, options: 1 and 9 refused, a doubled id, `other`; set on a `test` gate or
  a review refused; a task after an unanswered one refused; changed before the gate waits, refused
  after; each refusal of the answer writes nothing; `other` with a note; the message holds the id and never the label; nothing is started by a pick.
- Rust, files on records: a delivery, evidence, a finding and an addition each with two, in
  order; a file named twice or by nothing refused; a refused delivery leaves no row; 21 files over three
  findings refused; R16 for each owner, **a blind worker its own, not another's nor its cause's**,
  an agent of another intent; the start's removal keeps what any owner names; the budget on each
  route and through the link; a command kept through a cut arrives with its files.
- Unit, files in the panel: each in its place, none in the right column.
- Rust, kinds: each of the six made and read back; a reviewer on a gate, a gate's kind on a review, a
  gate with none refused; `code-review` when not said; findings of `tests` accepted, counted on the
  line, a cause; of `design` refused; a merge request's lists; an earlier command line's readers of
  `task list`, `task show` and the brief over the new answers; a review of an output with a commit
  refused, any other without one; the three languages have a word for each.
- Rust, the rest of the record: evidence with neither outcome from an earlier command line; a
  finding without an impact, a place, or with an unknown suggestion refused, by its place in the list,
  and nothing delivered; `P2-1`, `P3-1` counted by level; an addition by its reviewer, by the
  teamlead, refused to another worker; a drop without a reason refused; **the user's drop**: of a task
  to do, doing, a waiting gate; refused of a delivered one; its message to the teamlead once.
- Rust, the columns of 2.12: each written by its operation, for the user and for an agent, and left as it was when that is refused or
  rolled back; a decision changed twice names the state before the last; a reopened line has none; a blind worker reads its own task's only.
- Rust, decisions: for the teamlead and for the user, each of the four from each of the nine states, and what is
  refused; `revise` without a note; the user's change told once, with the tasks already made; no teamlead
  running; `intent.findings` set by the user alone; several causes; put off, together, done, dropped.
- Rust, corrected deliveries: each part replaced and the others kept; findings replaced while open, refused
  after a decision, added; a review started before and after the correction.
- Rust, what a task is given (2.15): who may name what and until when; the message of each answer; the reminder held until the answer; `--blocks` by the agent
  stuck, refused to another.
- Rust, commits: the trailer of another intent's task passed over; a link and its later one; one taken back.
- Rust, the line: the present cases of `progress`; `purpose`; the user's end.
- Unit: "Undo" within three seconds sends nothing, also with the panel closed meanwhile; the buttons of a decision in
  each state and for each who; an addition by the user reads "You added".
- Unit: a dropped task's line for an agent and for the user.
- Page tests (Chromium and WebKit): a click on a node opens the panel and the thread, the node in
  view; a note added to a gate is seen in the open panel, and the form has not moved (a row in
  `still.spec.ts`); a gate answered in the panel with a pasted picture leaves "needs you" and
  shows the picture; "← channel" keeps the panel, ✕ closes it, Esc in order; a chip pressed from
  the code view lands on the flow.
- To change: `conversation.spec.ts`, `needs.spec.ts`, `still.spec.ts`,
  `perf/conversation.perf.ts`, which look for the thread's head and the cards. Perf: item 5
  (200 / 500 ms) measured with the long thread opening beside it.

## 10. Limits

- **A gate passed without having seen an addition stays possible**: one written between the
  read and the press. The answer does not say what the user had seen, and this design adds no
  such check.
- An agent cannot open the files of a check, a finding, a note or an ordinary message (2.4).
- The texts of one task have no limit together: about five near 1 MiB each pass the 5 MiB `task show` reads (2.6).
- Files are never removed (data.md 1), and records that carry them will be many: a delivery with
  screenshots is some MiB for good. No limit in all is proposed; the count is to be looked at.
- The line of a waiting request follows the task its agent is doing **now**. A request raised in
  a channel by an agent that then starts a task is shown on that task; the link still goes to the
  card where it is.
- The mock is a picture: heights, the 55 %, the 560 px are chosen by looking, not measured. The
  graph's re-centring on a split was read in the code, not tried.
- The present version's pictures were taken of its sample mode with this design's sample text,
  not of the user's data. They have no template list and no "Questions" box, because the sample
  tasks used carry none.
- The user's screenshots were known here from their description only.
- How often a task has notes, or a review text beyond its title, in real data: not read.
- The rules of sections 2.11, 2.14 to 2.16 and 8.1 were read in the code, not tried. The table of section 6 was made by reading; a
  fact only a use of the present version shows could still be missing.

## 11. Open, decided last: a table of what happened

**USER**: «流水表最后决定做不做». It is in no step.

- **What it would be**: one append-only table beside the others, a row for each thing that happened to a task, a finding or a line: when,
  by whom, which record, what, with what words. Read to be shown; no rule would read it.
- **What it would add over the columns**: the whole course of a record. Every decision on a finding with its note, not the last and the state
  before; every correction, reassignment and reopening. Nothing in the panel as drawn needs it.
- **What it would cost**: about 320 lines and 330 of tests, a write in each operation, and rows that are never removed.
- **What waiting costs**: what happened before it exists cannot be recovered from the columns.
