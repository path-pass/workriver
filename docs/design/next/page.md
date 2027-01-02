# next: N4 in detail — the page

The main document is [README.md](README.md); the architecture is
[services.md](services.md). This file makes the page of N4 concrete: where every user
action lives, what the user sees of everything sent to an agent, the cards, an agent's
line and its output, the machines, "needs you", the names the page and the agents share,
what the page asks of the page service's API, how the page meets [perf.md](perf.md), and
what N4 does not do. **Section 21 is N4's plan**: the slices in order, the API by slice,
what is real before the real harnesses, the acceptance; the desktop client is
[client.md](client.md). What the page needs of another file and is not there yet is a
requirement of section 19.

Inputs, in order of precedence where they disagree: the user's decisions (README 3.4,
[services.md](services.md) section 1, decision 101 and the user's inputs below) >
[services.md](services.md) > the fixed files ([delivery.md](delivery.md),
[inputs.md](inputs.md), [chat.md](chat.md) sections 1 to 8,
[permissions.md](permissions.md), [data.md](data.md)) > [sidecar.md](sidecar.md) and
[runtime.md](runtime.md) > README section 8 (direction) > this file.

Screens to look at: [page-mock/index.html](page-mock/index.html), a static picture of the
design (plain HTML and CSS, no script, made-up data, Chinese UI text, light and dark). It
draws the user's answers to PROPOSED 1 to 20 (21 and 22, answered later, are not drawn);
nothing else in it is decided by being drawn.

Marks: **[one-way]** a choice later work builds on and could not undo without changing a
contract (section 17 collects them); **[two-way]** a name, a number, a placement;
**PROPOSED n** a choice of this file put to the user, each answered (section 20).

## 1. In one page

- **Three columns** (decision 101). Left, in two levels: the projects, or one project's
  intents (section 4); "machines" at its bottom. Middle:
  the work of what is picked on the left, or the machines. Right: the conversation of what
  is picked (and "needs you", decision 128).
- **An intent** picked: the middle shows its **flow** (all its tasks as one DAG, top to
  bottom), its **code** (one line's change against its base, decision 128) or its **agents**
  (their lines and one agent's output, decision 128); the right shows its channel.
- **A project** picked: the middle shows what belongs to the project and is listed nowhere
  else: its merge requests, its to-dos, its manager (the user, 2026-12-02: «提议 4： 行») and
  its schedules, opening on the to-dos; the right shows the project channel.
- **"Machines"** picked on the left: the middle shows the machines (section 6.2); the right
  keeps the conversation that was open.
- **A click on a task** in the flow opens its panel under the graph, in the middle (5.1a),
  and its thread in the right column (decision 128): the panel is what the task is, the
  thread what was said of it.
- **Names**: the page draws a task's id as one name, `i14#5` (decision 128), on its node,
  in its panel, in its thread's head, and as a chip wherever a message holds its id; a chip
  jumps to the node. Agents see and write the full ids (decision 133).
- **Everything the user says is a message**, to at most one recipient. Everything the user
  sends (a message, an approval's answer, a stop, a close) is a delivery and shows one of
  the page's words, always the same, beside the thing itself; a gate answer and a sweep show
  their receipt in the same words ([inputs.md](inputs.md) section 1.2).
- **Cards** are system messages drawn as cards, in the conversation: a gate, an approval, a
  model's question, a denial with "approve one retry", a task's delivery, a finding, a
  handoff, and the notice that something did not get through. A system message is a card by
  its record's kind (section 8); one with no record is a quiet line of its text.
- **The look is today's** (section 18): the dark left column, the river colours, the
  system font, the sizes and radii of [presentation.md](../ui/presentation.md).

## 2. The present page: kept, changed, dropped

The present page is the one N4 replaced; its code is removed from `frontend/web` (21.4). What
this page keeps of its rules is in [DESIGN.md](../../../DESIGN.md) and `docs/design/ui/`.

**The table is the plan as it was made.** The folders there are now are in
[code.md](code.md) section 4.4. What the table keeps and the tree does not have:

- `lib/text-drafts`: what holds a draft keeps it (`src/next/chat/Composer.tsx`,
  `src/next/intents/detail/drafts.ts`).
- `api/http.ts` and the page-load performance log: the calls are in `src/next/api/`, and the
  log was not carried over ([perf.md](perf.md) section 5).
- `@antv/layout`: the flow is laid out by `@dagrejs/dagre`.
- The chips of a task and an agent in `content/Chips`: they are `src/next/chat/refs.tsx`.
- The parts of `ui/` and `content/` that only the old page used, but for
  `ui/primitives/tabs.tsx`: a window of this page that is being built takes it up.

| Present | In N4 | Why |
|---|---|---|
| `index.css` tokens, `theme.ts` (system, light, dark), the colour roles, type, space and shape of `presentation.md` | **Kept** (section 18). **Two roles change meaning.** Orange (`--hold`, "an agent waits in its terminal") becomes "look at this: it cannot be confirmed, cannot complete or cannot be reached" (a machine cut off is orange everywhere, section 4). Violet (`--you`, "waiting for you, and what you picked") changes only in "picked": **violet marks where you act**: what waits for you, and the primary action (the primary button, a link). What is picked (a row, a node's ring, a file, picked lines, a switch's picked choice) and the focus ring take the ink mark (`--ink`; on the dark left column its own ink), section 4. `presentation.md` changes with N4 (section 19, item 13) | No terminal; colour means state, violet where you act (the user, 2026-12-03) |
| `ui/primitives/` (shadcn on Radix), `ui/Icon`, `ui/Tip`, `ui/CopyButton`, `ui/DraftField` | **Kept** | Material |
| `content/` (Markdown, Prose, Chips, the Mermaid diagram) | **Kept**; Mermaid loaded only when a message has a diagram. **A bare URL's end** (decision 136) is the earlier of the present CJK boundary rule and a library's answer, with no URL pattern of our own (21.4); "copy" on every code block (decision 150). Both pages alike (one copy of `content/`) | Messages are Markdown |
| `attachments/` (Thumbs, Viewer) | **Not kept**: the page's own `next/attachments/` (a message's files, the viewer) reads through R16 and runs nothing it holds (the row of `GET /api/attachments/{id}`, section 14); its viewer has no "open in a new tab" and no "ask" | A file belongs to its message; the old viewer opens a document from a blob of the stored type |
| `i18n/` with English, Chinese, Japanese | **Kept**, all three in step (CLAUDE.md) | Rule |
| `lib/` (`useResize`, `storage`, `text-drafts`) | **Kept** | Column widths; drafts survive a reload |
| `session/` (sign-in) | Replaced in the new entry by `next/app/SignInPage.tsx` and `next/api/session.ts` ([services.md](services.md) 4.2; 21.2 rule 2) | The user signs in on the page only |
| `api/http.ts`, the page-load performance log | **Kept and re-pointed** to the new calls (perf.md section 5) | The mechanism stays |
| `code/` (CodeLayer: the file tree beside the diff, "only show changed", the filter; FileDiff with diff2html) | **Its parts kept as the middle's code view** (section 5.2), written anew in `src/next/code/` (the tree, the diff as text rows from git's patch read by the page's own reader, `lib/patch.ts`), fed by R17 per line; the whole repository's tree (the switch "only show changed" off) is not in N4 | The user asked for code in the middle; R17 gives a diff, not a tree |
| `conversations/Turns.tsx` (bubbles, the status line under a message), the input box | **Replaced** by `chat/`, built new (the old page keeps its own until Z): the right column's conversation, a list of real rows scrolled by shadcn's message scroller (section 7.1), the @ picker in the existing `popover`; the status line draws a delivery's state (section 9) | One mechanism for all conversation |
| `content/Chips` | **Kept and widened**: a task's chip (its name and title) and an agent's chip, drawn from a reference in a message | Section 3.4 |
| `work/` (nodes, layout, findings, the gate's form, evidence) | **Changed** into `intents/`: one DAG drawn top to bottom, laid out by `@antv/layout`'s dagre as today; the line on the node. **The present page's panel is carried** into `intents/detail/` (its order, words and marks), behind one function that makes the panel's task from the service's answer | Decision 101; the user's input on the flow |
| `planning/Rail.tsx` | **Changed** into `projects/` (the left column): two levels, the projects, then one project's intents with a way back; "machines" at the bottom; the intents' actions on their rows | No workspace, no unit; the user's input on the third draft |
| `attention/` (Needs you, the sound) | **Changed** (section 7.2); the sound kept as today (section 18) | New sources |
| `agents/Agents.tsx`, `agents/Mark.tsx` | **Changed**: the middle's agents view (section 5.3); the mark kept | New states |
| `machines/Machines.tsx`, `Settings.tsx` | **Changed**: the middle's machines (section 6.2); settings keep theme, language, sound | New content |
| `agents/TerminalView.tsx`, `agents/Gate.tsx`, `@xterm/xterm` | **Dropped** from the page | No agent has a terminal. The desktop client's own terminal (decision 139) is not the page's and the page cannot reach it ([client.md](client.md) section 4) |
| `workspace/`, `planning/Seat`, `StartManager`, `Templates`, `Sort`, `Merge`, `Close`, `IntentHistory`, `attention/Backlog`, `commands/Run`, `dashboard/` | **Dropped** | No workspace, seat, template, roadmap merge, command run as the user, or dashboard |
| `mock/demo.json` | **Replaced** by sample data of the new model | Sample data is content |

## 3. The page's map

### 3.1 Columns (decision 101 and its correction)

| Column | Holds | Width |
|---|---|---|
| Left | The product name; level one, the projects (with "＋" at the list's head), or level two, one project's intents (section 4); a footer of "machines" and "settings" | 200 to 480 px, 248 by default, dragged as today; folds (⌘B / Ctrl+B) |
| Middle | What the left has picked: an intent's flow, code or agents (section 5); a project's merges, to-dos, manager and schedules (section 6.1); the machines (section 6.2) | The rest |
| Right | The conversation of the project or intent picked (section 7.1); and "needs you" as a second choice on top, with no number on its label (decision 128; the user, 2026-12-02) | 340 to 640 px, 420 by default, dragged and remembered |

The middle's switch is remembered per browser, not per intent: switching intents keeps
"code" if "code" was on. Picking "machines" on the left leaves the right column on the
conversation it had.

### 3.2 One thing, one place

The rule of decision 101, made checkable: **a thing's whole content is in one place;
anywhere else it appears only as a reference: one line that links to that place** (its
name or number as a chip, a node, a row of a list, one line of a notice). **A reference
has no details, and may carry the one direct action on that thing**, no other: a row of
"needs you" carries "mark read" for a message, and leads to what it names, with no
answering controls (7.2). **What can be answered, and a message to the user, has a second place
in the middle, its page** (5.4): one draft and one answer, drawn by the same modules. A
manager's or a teamlead's line where it is referred to carries "start again" when its
state calls for it (W6, W13). A reference says the thing's state in words when the thing is an agent or an intent
(its line's state, section 5.3's table, or README 5.2's), since that is what the line is
for. A list whose rows refer to things is a place of its own when it shows something no
one of those things holds: the agent's waiting list (5.3) is **the place of the order of
what waits for that agent**, and its rows show that order's facts (place, wait) beside the reference.

| Thing | Its one place | References elsewhere |
|---|---|---|
| A project, an intent: name, number, state, machine, its actions | Its row on the left | The middle's and right's titles name it in one line; the middle's title also says the intent's machine and its state |
| An intent's goal and delegation note | The top of its flow | — |
| A task: its facts (name, kind, line, state, agent, dependencies, started with and ran), its text, what was added to it, the finding that caused it, its evidence, its commits | Its panel (middle, 5.1a) | Its node in the flow; its chip in a message; the head of its thread (its name) |
| The delivery note of an implement, a research or a review task | The output link in its panel, with a short note inline | Its delivery card in the thread (one line, "see the result") |
| A finding: its name, text, state, the decision's note, the tasks it led to | Its row in its review's panel (5.1a) | Its card in the review's thread (one line, "see the finding"); in the input of each task it caused, its name and text, which open it |
| A gate's answers, and the form that answers it | Its panel's output (5.1a), and its page (5.4) | Its node's marks; a row of "needs you"; its card in its thread (one line, "answer it" or "see it") |
| Approvals | Their cards in the task's thread (right), and their pages (5.4) | A node's marks; a row of "needs you"; in the panel, the request an agent waits on, which opens its card |
| A line: repository, branch, state, merge requests and their results | Its entry in the flow's line key (middle, section 5.1) | Its branch on each of its nodes; the code view's line picker names it |
| A project's merge requests across its intents | The project's merges (middle) | A line's result in the line key; the request's notice in the channel (one line, a link) |
| A project's schedule: its instruction, its rule, when it is due, its actions | The project's schedules (middle, 6.1) | A run's card in the channel |
| An agent: its line (state, actions), its processes, its output | The agents view of its intent, or the project's manager view (middle) | Its name as a chip wherever it appears; a manager's line on its project's row and level two's head (section 4) and a teamlead's on its intent's row, each with "start again" as its one action |
| A message, and the state of its delivery | Its place in a channel or a thread (right) | A row of "needs you" (first line, "mark read"); a row of the agent's waiting list (first line, "take back" on the user's own waiting message) |
| The order of what waits for an agent | The agent's waiting list, at the top of its output (section 5.3) | "3 waiting" on the agent's line, which opens it |
| A machine, and its harnesses | Its card in the machines (middle) | Its name on an intent's row; a row of "needs you" while it is cut off, or while a harness's sign-in there has expired or its quota is used up |

### 3.3 Addresses **[one-way]**

An address names objects by id, so a link survives a supersede (the new intent has a new
id) and names exactly what was looked at. Display numbers are only shown.

| Address | Shows |
|---|---|
| `/` | The last place the user was on, else level one of the left column and "pick a project" |
| `/p/<project id>` | A project: middle its to-dos (6.1), right its channel |
| `/p/<project id>/i/<intent id>` | An intent |
| `…?view=flow\|code\|agents`; of a project, `…?view=merges\|todos\|manager\|schedules` | The middle's choice. Of an intent it is the middle's alone: the `task`, its `finding` and what the right column shows stay in the address, whichever control leads to the view (`goToView`) |
| `…?view=schedules&schedule=<schedule id>` | A project's schedules with that one, or that suggestion of one, brought into view (where a suggestion's card leads), whatever became of it; beside another view it is left out |
| `…?view=code&line=<line id>&commit=<full id>` | The code view at that line and that commit of it (where a merge gate's commit leads); without the commit, the whole line. Beside a `task` its thread, or what was there in its place, stays on the right |
| `…?task=<task id>` | The flow with that task's node picked, its panel under the graph and its thread open (where a task's chip leads), whatever view this browser kept; the kept view does not change |
| `…?task=<task id>&finding=<finding id>` | The same, with that finding of the review unfolded, marked and brought into view; without a task it is left out. Another finding of the same review, or none, is no new entry in the browser's history, wherever it is picked; nor is an address gone to again |
| `…?commit=<full id>` | The flow with the node of that commit, which is no task's, picked, its panel under the graph (5.1b), the channel on the right; beside a `task` it is left out, but with `view=code` |
| `…?task=<task id>&talk=channel` | The same, with the channel (or a `thread` of it) on the right in place of the task's thread; without a task it is left out. Beside `right=needs` it stays, so that "conversation" goes back to what was there |
| `…?view=answer&task=<task id>`; `…?view=answer&message=<message id>`, of a project's channel `/p/<project id>?view=answer&message=…` | The page of that gate, or of what that message asks or says (5.4). What was read puts a wrong project or intent right; the kept view does not change. Without one of the two it is left out |
| `…?agent=<agent id>` | The middle's agents view with that agent's output |
| `…?thread=<message id>` | The right column on that thread |
| `…#m-<message id>` | The conversation at that message (needs the anchored read of section 14.1) |
| `…?right=needs` | The right column on "needs you" (decision 128); on `/` too, since "needs you" is over every project and is reached with nothing picked |
| `/machines`, `/machines/<machine id>` | The machines in the middle, that machine's card open |

An address of an intent that was superseded shows that attempt, marked "earlier attempt,
abandoned", with a link to the present one. An address of something the reader may not
see, or that is not here, shows "not here" and nothing of it (an id carries no right,
permissions.md rule 4).

### 3.4 Names: the page's drawing of an id (decision 133)

The user, 2026-12-02, replacing PROPOSED 9: «给agent的，和允许agent发的都长id only比较好吧？ 给agnet选择他会用哪个？»
and «行 这都页面机器查表就行了 不会影响后台逻辑对吧». **Agents see and write full ids only**:
the messages given to an agent, the command line's output and its arguments carry full ids
(data.md section 3, "the command line and the API take full ids only. No prefixes, no
`i12#7`", stays). **A name such as `i14#5` exists only on the page, for the user**: it is
how the page draws an id. Nothing is named a second way: the page draws every id the same
way wherever it shows it.

| Object | What agents see and write | What the page draws | A click goes to |
|---|---|---|---|
| An intent | Its id | `i14` (its display number, README 5.1) and its title, as a chip; its row on the left; the middle's and right's titles | The intent |
| A task | Its id; in a message, `<#task:ID>` (chat.md section 2) or the bare id | **`i14#5`** (decision 128): the intent's display number, `#`, the task's number in that intent, counted from 1 (decision 81), and its title, as a chip `i14#5 冲突提示`; its node; its panel; its thread's head | The intent's flow, the node picked, its panel and its thread open (`?task=`) |
| An agent | Its id; in a message, `<@agent:ID>` or the bare id | Its name, `worker-3`, with its mark, as a chip | The agent's line and output (decision 128) |
| A line | Its branch | Its branch, `feat/offline-ui`; never "line N" | The flow with that line's nodes marked |
| A commit | Its hash | Its short hash, in mono | The code view at that commit |

**(a) Drawing an id.** In a message's text the page draws as a chip every reference of
chat.md section 2 and **every bare full id** of a task, an intent or an agent that an agent
wrote without the reference form. A chip names what the id names, for ever: an earlier
attempt's task keeps its own name with "以前的尝试" after it (decision 81), since the id
does not move when an intent is superseded. **An id that names nothing recorded, or that the
reader may not read, is drawn as "不在这里"** (the id's first 8 characters in mono, quiet,
no title, no link): an id carries no right, and its name and title come only through the
reader's scope, the one `access` builds for the reader ([permissions.md](permissions.md)
rules 3 and 4; chat.md section 5).
**A chip stays in its sentence**: its number never breaks, and a title is cut at 12 em with
an ellipsis, whole on hover and on focus. Only a thread's head, which has the line to
itself, has the title whole.

**One rule for code** (the user, 2026-12-03, answering PROPOSED 21: «行，按你的»): **an id in
a message's prose is drawn as its name; an id inside code (a fenced block or inline
backticks) is shown as written**, as the full id, text that copies as it is. Inside code
the full id has a **hover hint** (and the same on keyboard focus) that says what it is:
the task's, intent's or agent's name and title (`i14#5 冲突提示`), or "不在这里" when it
names nothing recorded or the reader may not read it. The hint reads nothing of its own and
adds no link.

**One rule: the conversation draws ids as names; the output is the record** (the user,
2026-12-02, answering PROPOSED 20: «agent视图保持原样吧， 对话里的长id才自动转换 怎么样»). Only the
conversation, its messages in channels and threads and its cards, draws a full id as its
chip. An agent's output view draws none (below).

**(b) Typing a name.** When the user types `i14#5` or `i14` in the input box, or picks one
from the completion "#" opens, the page shows it as the chip it resolves to in the
project, and **turns it into the full id when the message is sent**: a task into `<#task:ID>`, an agent
named in the text (only by "@" and its name, 7.1: a reference, never the recipient) into
`<@agent:ID>`, an intent into its bare id (chat.md section 2 has no
intent reference; the page draws the bare id back as `i14`). A name the page cannot
resolve (no such intent or task in this project now) **stays text**, and the box says so
before sending, under the text: "i99 不是这个项目里的 intent，会按原文发送". The user's own
text is sent as written otherwise. **Names are found in prose only**: the text of the
Markdown parse outside links and code (fenced, indented or inline), by the renderer's own
parse (`content/syntax.ts`: CommonMark with GFM's extensions) and the same definition it draws
chips in (`content/inProse.ts`); a URL or a code block is sent as written. The limit: a
mention glued to a URL with no space between (`https://x.org/a@worker-3`) is part of the link
and is sent as typed. **Only "@" and its name names an agent; a bare name is ordinary text** (the user,
2026-12-10; `chat/compose.ts` `naming`). **So when the user types `i14#9`, the agent receives
the task's full id and never sees the name** (the user's question, answered by decision
133): the name is the page's drawing only, and nothing that reaches an agent carries it.

**All of this is a lookup of the page service** (decision 133): ids to names for a page of
messages, names to ids for the input box. **Nothing in the data service's rules, in chat's
`post` or `form`, or in the command line changes**, and no agent's prompt carries a name.

- **The reads**: the chat read's answer carries, for its page of messages, one map of
  every id found in their texts (references and bare full ids, those inside code too, for
  their hover hint) to its kind, its page
  name, its title and its attempt, or "not here" (section 14.1). The service finds the
  ids by one scan of the page's texts and resolves them with batched named reads, a fixed
  number per kind (the rows; for intents and tasks also what follows their intents, for
  the attempt); **there is no request per id**. Typed names are resolved by one read for the
  names in the box as the user types (`GET /api/names`, for the line under the box), and
  by one more for those not resolved yet when the message is sent. Section 19, item 8.
- **An agent's output** (section 5.3) shows everything as the agent wrote and ran it:
  full ids stay as they are, as text, **with no chip anywhere in it**: not in a command,
  its arguments or its output, and not in the agent's own text or its thinking. The output
  read therefore carries no map of names.

### 3.5 What is dragged over the page

A browser loads a file, a link or an address dragged as text that nothing takes: Chromium in a new
tab, the system's WebKit, in the desktop client, in the page's place, with what the user was writing
there. **On every page, the sign-in page too, what is let go where nothing takes it changes nothing**
(`src/next/app/drops.ts`), however quickly it is let go. Taken are:

- a row being ordered, by the rows of its list (W11, W18);
- a file, by a form that takes files (5.1a), its text fields included;
- a text or a link, by a text field the user can write in, as the system does it; not in a form that
  takes files.

## 4. The left column (R1): two levels

The user's input of 2026-12-02 on the third draft: «左侧边栏层级不清楚 现在的版本也不清楚，做成两层试试，
先project，点进去之后显示单个的project下的intent一览，可返回». The left column shows **one level
at a time**: the projects, or one project's intents. It is still the one place the intents
are listed (decision 101).

**Level one: the projects.**

- **Each open project** is one row: its title; one quiet line with its manager's line
  state (the crown, then the words of section 5.3's table, the first row that holds, with
  "start again" where that table offers W6); its count of intents under way, written with
  its words ("进行中的 intent 5");
  and its **needs-you number** (below) over the project channel and all its intents, so
  nothing that needs the user is hidden by being one level down.
- **What waits in an archived project is in no number** (decided by the user 2026-12-09):
  not in its row, which level one does not have, and not in the other projects' sum of
  level two. Archiving is not refused for it.
- **A click on a project enters it** (level two) and picks it: the middle shows the
  project (section 6.1), the right its channel (the user, 2026-12-02).
- **The list's head**: "项目" and, at its right end, "＋" (add a project, W1; its tooltip
  and accessible name "添加项目"). Adding a project belongs to the list it adds to, so it is
  only on level one.
- Order: as the projects were added. **Archived projects are not listed and cannot be
  restored on the page before the cutover**: a project can only be archived; listing and
  restoring come after the cutover (the user, 2026-12-13: «b», against the manager's
  recommendation, and «b，main切换后再做»). Until then the "archived (N)" row this list had
  is not built.
- **The footer, on both levels** (the user's input on the mock, 2026-12-02: «这块太丑了»):
  one compact row under a hairline, aligned with the rows above (the same 8 px inset and
  row height), two buttons:
  - **"机器"**, an icon with its label (the correction to decision 101): it opens the machines
    in the middle. When something is wrong it says what, in words, in orange (`--hold`, the
    colour of "cannot be reached" everywhere, section 2): "机器 · 1 台断线", "机器 · 1 台登录过期", "机器 · 2 台有问题"
    when the kinds differ (each machine counted once); when nothing is wrong, the label alone,
    or, quietly and in the ink of the label, "机器 · 1 台还没连上": a machine never connected is no
    trouble and is said only when there is none. No unexplained dot. It
    carries no needs-you number: a machine cut off and a sign-in expired belong to no
    project, and are said by these words and by their rows in "needs you" (7.2).
    A cut is counted here at once; "needs you" waits its two minutes and for work (7.2).
    The row has one height and its buttons one place, whatever it says and in whatever font:
    "机器" has all the room left of "设置", so that no edge moves when a trouble comes or goes,
    and a press on it holds when the words under it go. The number is never cut; the words
    after it are, with "…", and at the narrowest the icon gives way too. Hover or focus shows
    the whole, and a screen reader has it whole.
  - **"设置"** (theme, language, sound), at the row's right end: its icon alone, always, so
    that the words beside it have the room; its name on hover and on focus, and for a screen
    reader.
  Picked (the machines open in the middle), "机器" is drawn as a picked row is.

**Level two: one project's intents.** The user, 2026-12-02: «project和intent不要放在同一层级».
The project is **the column's head**, a level above, not one more row among its intents;
the intents are the list under it.

- **The head**, fixed under "go to" (it does not scroll with the list), closed by a
  hairline:
  - "← 所有项目" (back to level one), and at the row's right end, when not
  zero, "其他项目" followed by the needs-you number of the **other** projects, so a gate
  elsewhere still shows and the number says whose it is (the user, 2026-12-02: yes for
  now). Esc on the left column also goes back.
  - The project's name as the column's title (larger than a row's title, 17 px against
    13 px) and its menu "⋯" with two entries: **the project's rules** (below) and, under it,
    its settings (W2, W2a, W3, W5: title, the manager's and the teamlead's
    default harness and model, whether a merge needs the user's yes, **where the manager runs** (decision 185: the manager's machine, not the project's; the always-on machine by default; an
    `active` one; changed only while the manager is closed or stopped, [services.md](services.md) 6.5),
    repositories, archive). Starting the manager again is not in it: it is the manager's action, on the
    line below.
  - Its manager's line (the crown, its line state as on level one; "start again" where
    section 5.3's table offers W6).
  - **"项目页"**, then quietly "频道 · 合并 · 待办 · manager · 定时指令" and "›": the action that picks
    the project itself (middle 6.1, right its channel). Picked, it is drawn as a picked row
    is (below).
- **The list's head**: "intent" and, at its right end, "＋" (new intent, W8: title, goal,
  size, the teamlead's harness and model), as level one's list has "项目" and "＋". Size is
  `S`, `M`, `L` or none (decision 132: it can be set on the intent itself).
- **Its intents**, one row each: its name `i14` in mono (section 3.4), title cut to one
  line, its **size** after the title when it has one (`S`, `M`, `L`, decision 130; quiet:
  10 px mono in the column's second ink, no box, no colour, since no rule reads it), and,
  at the first line's right end, its needs-you number when not zero; then one
  quiet line: its state in words (README 5.2's table, the first that holds; "needs you"
  in violet), and **at that line's right end, its machine, in its own place**: a small
  machine mark and the machine's name in mono, never inside the state's sentence; in
  orange when the machine is cut off (as everywhere, section 2), and then the state says
  "cut off since 14:02" (README 5.2); a draft with no machine says "还没有机器" there. (The user,
  2026-12-02: «intent没显示在哪台机器».) An abandoned intent with agents still to close shows "closing N agents" until N
  is zero: **after the cutover** (the user, 2026-12-13, «a»).
- **Which intents**: every intent that has started (decision 129): the drafts being
  prepared for delegation and the delegated ones. What has not started is a to-do, in the
  project's roadmap (6.1), never on the left.
- **Order**: by rank. Drag a row, or Alt+↑/↓ on it, to rank (W11). Drafts are in the list.
- **The picked row** (the bar and the semibold title above) opens to two more lines: its teamlead's name (a chip that opens the
  agents view) and its row menu "⋯": edit title, goal, delegation note and size (W9; the
  note is `brief`), the teamlead's harness and model (W10: a draft, or once the teamlead
  has ended), delegate to a machine (W12,
  draft only, same picker in the rail and the middle), start again (W13), abandon
  (W14, draft or delegated), supersede (W15, draft or delegated), split (W16, delegated),
  mark done (W17). Each is offered only in the state its row allows (section 10); a
  refused one shows the refusal's words in the dialog. Where the state itself calls for
  one (start failed, teamlead closed, stopped, finished with the
  manager), that action is also a button on the row's state line.
- **Delegation (W12)** lists every machine except a removed one. Unlike the plan's
  list of eligible machines alone, an unavailable choice is greyed with one reason,
  as in the recipient picker (7.1). A missing machine left the user wondering why
  it could not be picked (2026-12-24). Show "not connected yet", "cut off since"
  with the time ("not connected" if unknown), or the instruction to add the
  teamlead's harness on that machine. The user changes the harness in W10.
  Check eligibility again on each update, including while the dialog is open.
- **Ended intents** (done, abandoned) are behind "ended (N)" at the end of the list,
  folded, read whole when opened ([services.md](services.md) 4.3: a bounded list is read
  whole). When the row offers `reopen` (W13), a picked done intent has "Reopen"
  beside its state. For a finished team still with the manager, "Mark done"
  stays there and "Reopen" is in the row menu. An abandoned intent, including
  an attempt that was superseded, offers neither.
- **A superseded number is one row**: the present attempt. Its earlier attempts are under
  it when it is picked: "earlier attempt, abandoned", a link (decision 81). A split has its
  own number and row.

**A project's rules** (`projects/RulesWindow.tsx`, `RulesTabs.tsx`): three texts the user writes, each
for certain readers ([data.md](data.md) 6.1), in a window wider than the settings', opened from
the menu "⋯" or from a suggestion's card (8.1).

- **Three tabs**: "Everyone", "Running the work", "The manager". Each has one line on who reads it
  and what belongs there; its version and since when, "none yet" when it was never in force; the
  text in a field; that it is not kept from any agent, and that no password or token belongs in
  it; the room left once less than a tenth is, counted as the service counts it, without the white
  space at the end (the other characters that the service takes out still count, so it can say too
  long for a text that just fits); and Save, for that text alone. A tab says when a suggestion waits
  in it and when what is written in it is not saved; the room of both words is kept beside it while
  they say nothing. The window opens on the tab it was asked for, else on the first. Its top stays
  where it is and it grows downwards. So the tabs do not move under the pointer. In a narrow window
  they take more lines, and none is hidden.
- **What is written lives with the page, not with the window** (`projects/rules.ts`, held by
  `RulesHome`): for each text, by project and audience, its draft and its save. A draft is the text
  and the version it was started from, the one that was drawn. Neither another tab nor closing the
  window loses one. An emptied text is a draft too (`lib/text-drafts` would drop it, and holds no
  version); one that is again the text in force is none. "Discard my changes" takes one away.
- **One save of a text at a time**, whichever window began it. A window opened again is in the save
  that is on its way: Save and "Discard my changes" are off until it ends, typing goes on, and its
  refusal is shown there. What follows when it ends is done once, by the page. What was typed
  meanwhile stays, the text from before it too. It goes on from the version that was made only when
  the text read back is the one sent, white space at its end aside: else another window can have
  written since. Refused, whatever the reason, what is written stays as it is, with the version it
  was started from.
- **A suggestion stands above the field**: who suggested it, a link to its message, every line of
  both texts in the code view's colours, never folded or cut, and below its end Accept, Decline
  and Edit. Both sides are drawn by `visibleStrict`, as the command of an approval is: a rule can hold
  a path or a command, and two that differ must not look the same. So a character that shows nothing
  and that the one normal form leaves ([data.md](data.md) 6.1) has its mark, inside an emoji too, and
  so has a space that could pass for the plain one; plain white space at a line's end has none.
  The field has the text without marks. Edit puts the suggested text into the field, but never in the
  place of a draft; saving it is the user's own save.
- **Nothing is answered that was not read.** A tab keeps the suggestion it was opened with, drawn
  against the text it was opened with. When another suggestion, another text in force or an answer
  from elsewhere is read, the change stays as it is, a line beside the buttons says that it no
  longer stands, Accept and Decline are off, and a button opens the present one. One that comes
  while the tab shows none is drawn when the user asks for it. An answer names the one drawn.
  After a button that draws one, the keyboard is at its beginning, and the second click of a
  double click answers nothing. What is read moves nothing in the window.
- **A save from an older window is refused** (`projects.rules_changed`): the line says so, the
  user's text stays in the field, and "show the present text" draws the present text against it
  by the same lines. A save beside it takes the place of the version shown. That version goes with
  the comparison, and the draft keeps the one it was started from: once the window was closed, a
  save is refused and compared again. So no save takes the place of a text that was not shown.
- The rules are read once for the window and the cards, and only while one of them is open
  (`RulesHome`).

**Colour means state; violet marks where you act** (the user, 2026-12-02, asked what the
two fills of the left column meant, then: «这两个颜色都不需要»; and 2026-12-03, to the
manager's recommendation: «先按你推荐吧 反正ui好改»). A colour says a state: a state's dot, a
machine cut off (orange). **Violet marks where you act**: what waits for you (the needs-you
number, "waits for you") and the primary action (the primary button, a link). **What is
picked and what has focus are drawn with the ink mark**, the text's own ink (`--ink`; on the dark left column, the column's ink), which
neither a state nor an action uses: a picked thing cannot be read as waiting for you, and a
state's colour stays visible beside it. This is the one rule; every place below follows
it, none is an exception:

- "Needs you" fills no row: the number at the row's right end says it (below).
- **A picked row** of the left column: a thin straight bar (2 px, ink, square ends, its own
  element, never bent by the row's rounded corners) at the row's left edge, and
  the row's title in semibold; it stays visible on any row, needs-you or not. The same
  mark shows the picked "项目页" in level two's head and the footer's "机器" while the
  machines are open, the picked file in the code view's tree (5.2) and the picked agent in
  the agents view (5.3).
- **A picked node**: a 2 px ink ring on its border; the nodes of a line picked in the key:
  a 2 px ink frame 2 px outside the node, the rest dimmed (5.1).
- **A switch's picked choice** (the middle's flow / code / agents and merges / to-dos /
  manager / schedules, the right column's conversation / needs you, the narrow bar's places): its text
  in ink and semibold, its line (an underline, the narrow bar's top line) in ink. It is what
  is picked, not where the user acts (the manager's decision on the shell's review, 2026-12-04).
- **The focus ring** (13): ink. The primary button and a link stay violet: they are where
  the user acts, not what is picked.
- A row takes a quiet fill only under the pointer (hover), never as a lasting mark.

**The needs-you number: one meaning, one look.** The user, 2026-12-02: «现在的UI的数字有点迷惑
看不懂数字的意思», «不需要明细，右边的需要你就不需要数字了；数字的样式不好看».

- A number drawn in the needs-you style means only **how many things wait for the user in
  this scope**: gates waiting, approvals pending, tasks their agent stopped on, intents whose
  teamlead does not run, a manager that is not started again (on its project's number alone), reviews with
  findings the user is to decide, questions that wait for the user (8.4), changes of the rules
  suggested (on their project's number alone), unread messages that @ the user (the
  project rows of 7.2). The footer's "机器" covers machines. An intent whose only
  thing that waits is its teamlead keeps the word that
  says why ("Stopped", "Stuck", "Teamlead closed by you") beside its number. It is on a project's row (the project and all its intents), an
  intent's row (the intent, its channel and its threads), beside "← 所有项目" ("其他项目",
  all other projects), and on the narrow bar's "projects" (all projects; the user, 2026-12-02).
  Nowhere else: not on the right column's "needs you" label, and no breakdown on hover.
- A waiting gate or pending approval counts once in its intent and once in its
  project (a manager's approval only in its project). Its card has no recipient,
  so it adds no unread message. A gate leaves the count when answered. An approval
  leaves when settled, even if the user sent the answer earlier. The same holds for a question
  that waits and a change of the rules suggested: neither is an unread message as well.
- **Every other count is written with its word** and in the text's own style: "4 条回复",
  "进行中的 intent 5", "已结束 (6)", "卡住了 1" in "needs you"'s groups.
- **Its look**: a solid pill in the violet of "needs you" (`--you`; on the dark left
  column `--rail-you` with the column's own colour as its text), 18 px high, at least
  18 px wide so one digit is a circle, 11 px semibold tabular figures, centred; at the
  right end of its row's first line, in line with the title. It is never an outline,
  never beside a word that counts something else, and "99+" past 99. (Slack draws a
  mention count as a solid filled pill at the row's right end; this follows it, in
  workriver's violet, since a red here would read as a failure.)

**The intent's machine in the middle**: the middle's title line says where the intent
runs, after its name: "i14 离线同步 · 在 desk-mini" with the machine's state ("已连接", or
"断线，自 14:02", cut off since the time it was last heard, in orange), and a click on the machine's name opens the machines at that
machine's card (`/machines/<machine id>`). A draft says "还没有机器" there. While a delegated
intent has no team yet, or one still starting, and its machine is cut off, a line under the title says "Waiting for
desk-mini to connect before starting i14."

**What the middle and the right show at each level** (the user, 2026-12-02: «行»):

| The user | Left | Middle and right |
|---|---|---|
| Opens the page | The level of the last place (`/` goes there); with none, level one | The last place; with none, "pick a project" and nothing in the right |
| Clicks a project on level one | Level two of that project | The project (6.1) and its channel |
| Clicks an intent on level two | Unchanged | The intent (section 5) and its channel |
| Goes back to level one | Level one | **Unchanged**: what was open stays open until another project or intent is picked |
| Picks "machines" | Unchanged | The middle shows the machines; the right keeps its conversation |
| Follows a chip, a row of "needs you", ⌘K or an address to another project's intent | Level two of that project | That intent |

- Windowed (perf.md 3.2), with a filter by name and title over the level shown (no
  message search, chat.md section 8). ⌘K opens "go to" over all projects, intents and
  tasks; typing a task's name (`i14#5`) goes to the task. Finding tasks in it comes
  **after the cutover** (the user, 2026-12-13, «a»).

## 5. The middle: an intent

A switch at the top: **flow | code | agents** (decision 101 names flow and code; "agents"
is decision 128). The middle's title line names the intent in one line (a reference, `i14
离线同步`), says where it runs ("在 desk-mini · 已连接", a link to that machine; section 4) and
holds the switch.

### 5.1 Flow: one DAG, top to bottom

The user's input of 2026-12-02: lines may exist inside; on the page an intent's flow is
**one big DAG**, not columns per line; a task shows the name the page draws for its id
everywhere (section 3.4).

- **At the top**: the intent's goal and its delegation note, folded to two lines with
  "more" (their one place). Under them, once the team has finished, its handoff, cut, with "Show
  more": its message is to the manager and so folded in the conversation (7.1).
  Show it only while the team is `finished`. Reopening hides it even though the
  message remains. The next finish shows the new handoff.
- **The line key**, under the goal (the user, 2026-12-02, after asking «unit过多颜色不够怎么办»:
  «行»). One entry per line, in the order the lines were made: its branch
  (`feat/offline-ui`), its repository, where it stands
  (open: in progress, waiting, "done, not reviewed" with no delivered review of a commit, ready to merge, or ready to close for a spike, which is never merged; else closed, dropped: [data.md](data.md) `line`), and its merge requests' results ("merged a91e3b4", "failed",
  "withdrawn", "requested"; each links to the project's merges; one asked for while the key is drawn shows once the reader draws it again). It is the one place of a
  line's facts. **Lines have no colour**: no swatch in the key, no stripe on a node, no set
  of colours; on the page a colour says a state only, as on the left column (section 4).
  - **To see one line**, click its entry: that line's nodes are marked and the rest are
    dimmed; the graph stays whole and keeps its layout; a second click on the entry, or
    Esc, shows all again. It works the same for 3 lines or 120. **The mark** of "this node
    is of the picked line" is a 2 px frame in ink (`--ink`) 2 px outside the node, and the
    other nodes at 35 % opacity: the ink mark of section 4, so the node's own state colour
    stays visible inside it. The counts line then says "只看 feat/pdf-fonts 的节点".
  - **Many lines**: with more lines than fit (the large intent has 120) the key shows one
    row and "+ 112 more", which opens it whole with a filter by branch.
  - **Folding**: "收起 ‹" at the key's right end folds the whole key to a few words, "▸ 8
    条线"; a click opens it again. The page remembers it (one setting of this page, kept
    across visits and for every intent) until the user opens it. A picked line stays
    picked while the key is folded, and the folded key says so: "▸ 8 条线 · 只看
    feat/pdf-fonts".
  - **A picked line has a strip** under the key: its title, its branch and base, what it is for; of one that has ended, who, when and
    why, and under that a closed one's handoff, cut, with "Show more", read when the line is picked. At its right end the user ends an open line
    (W41), while the intent is under way and its team works.
  - **They move nothing** (10): an entry keeps the room of the longest word it can say, of its state and of each request's result. In the strip an end that comes while the
    line is picked is one cut line in the button's place; what it is for, the end whole and the handoff are drawn when the line is picked again.
    Of one opened again meanwhile the room of its end and its handoff stays, empty.
  - **Too narrow for an entry**: its branch and repository are cut, never where it stands; a hint has each whole, and in the strip the branch with its base.
- **A spike** (decision 131): a line whose branch is `spike/…`. Its entry says so in words,
  "实验 · 不合并", in place of merge results; it never has a merge request and never appears
  in the project's merges. When it is closed its entry shows the start of its handoff
  ("学到的："): of one closed while the key is drawn, once the reader folds it, opens it or comes back, so that the entries beside it stay. Its nodes are drawn as any line's. A line's kind is its branch prefix and
  nothing else: `feat/`, `fix/`, `chore/`, `spike/`; an intent has no kind.
- **The product's refusals are shown as it gives them.** `line add` and `line edit` (a
  branch that is its base, or one without `feat/`, `fix/`, `chore/` or `spike/` and a
  name) and `merge request` on a spike are the teamlead's commands, refused with the
  sentences of README section 5.3 and 5.6. The page does not rephrase them: where they
  appear (the command's result in the teamlead's output, 5.3) they are the product's own
  words, from the dictionaries.
- **Counts by state** in one line ("2 doing · 1 gate waiting · 5 delivered"), from the
  intent read itself (section 14.1).
- **The graph**: every task of the intent is a node, every dependency an edge, laid out
  top to bottom by `@dagrejs/dagre` (as today, with the direction turned): a task
  with no incoming edge is at the top. Each task sits below its prerequisites
  and a review below the work it reviews. A task that answers findings sits below
  each task that reported them.
  The review's record names the task (`reviews`, with `reviewed_sha` for the commit
  reviewed on delivery) or the exact version given for `review`. In the latter case
  the line starts at the task that handed in that version. For each recorded cause,
  draw a line from the task that reported the finding to the task that answers it.
  For each current input or version to revise, draw a line from the task that
  delivered it (a gate for its answer). Both ends must be in the graph. Draw one
  line per pair, in order of precedence: `after`, `blocks`, review, finding, input.
  Review, finding and input lines alone add no wait and leave `after` unchanged.
  Only an input line is omitted if another path already connects its ends.
  The layout worker considers these candidates in order of source and target id.
  It removes each in turn and keeps it out only if it can still reach the source
  backwards from the target, including through other input lines. The worker uses
  the remaining edges for placement and sends them back with the positions.
  Lines play no part in the layout: a dependency across lines is an edge like any other.
  The graph is wider than the column when many tasks run side by side; it scrolls both
  ways, and the minimap of React Flow shows where one is.
- **A node** keeps today's shapes and state colours: square corners for implementing, a design
  and research, a pill for a review and for tests, a double frame for a gate; water for done, amber for under way,
  violet for waiting for the user, neutral for not started, a dropped task as today.
  On it: **its name `i14#5`** in mono, **its kind** (the icon and the word, below), its title
  (two lines at most), and **its line**: the
  branch under the title, quiet, cut from the left when long (`…/offline-ui`). The agent's mark on a node with an agent, until the task
  is done or dropped; it flashes only on a task under way whose agent is working. A blind task says
  "blind", beside the branch. A review's node has its reviewer's short word ("Code", "Sec.", "Arch."), never cut; hover and
  focus show the whole name. Delivered implement work with no check run has the present small mark, "No tests run",
  at its corner. Nothing else: the rest of a task is in its panel (5.1a).
- **What a task is called** is one word everywhere (`intents/kinds.ts`): on its node, in its
  panel's head, on the card of a message about it, on a gate's row in "needs you"; the present
  page's words and icons in three languages. A review is called by its reviewer ("Code review",
  "Security review", "Architecture review"), a gate by its kind ("Manual deploy", "Manual test",
  "Confirm design", "Merge"), the others by their kind ("Implement", "Design", "Research", "Tests"). A
  reviewer or a gate's kind the page does not know is called by the kind ("Review", "Manual step").
- **A click on a node** picks it (a 2 px ink ring on its border, section 4) and opens its panel
  under the graph (5.1a) and its thread in the right column (decision 128). **A node has no "add to message"**, and neither has a thread's
  head (the user, 2026-12-02: «按你的提议吧»): picking the node already opens its thread, so a
  button beside it would fight with the pick, and it would not say where it adds. To name a
  task in a message the user types "#" and picks it from the completion, or types `i14#9`,
  which the page recognises (section 3.4, decision 133). The node, the panel and the thread stay in step: picking another node moves
  both. A task's chip anywhere does the same, and scrolls the node into view.
- The large intent (120 lines, 1,500 tasks): the title line, the line key and the counts
  are drawn first and take a click; the layout runs off the main thread, with a quiet
  placeholder where the graph will be, and React Flow draws only the nodes in view
  (perf.md items 2 and 16, section 15).
- **As built (P3)**: the layout is P0's choice, `@dagrejs/dagre` 3.1.4 with the
  longest-path ranker, the edges reversed and the direction bottom to top, in one Web
  Worker for the page; a node is 168 × 64 px. **It runs again only when the graph's shape
  changes** (which tasks and which pairs are connected): a task's state, title, agent
  or line redraws its node alone and moves nothing; a new task or dependency is laid out in
  the worker while the old picture stays, and replaces it when it comes (a new task is not
  drawn until then). **The picture is one value** (the shape it was laid out for and its
  places) that a finished layout replaces whole: until then the picture before is drawn
  entire, its edges included. The picture decides which nodes and edges are drawn; the live
  read gives only each drawn task's state and facts, and a task the read no longer has keeps
  what it last showed until the next picture. The layout's own state (being laid out, failed
  with "try again") is shown beside whatever picture there is, and is the state of one
  request: a new request (a new shape, a retry) starts with no failure, even for a shape
  whose earlier request failed. A layout request belongs to the view that asked: leaving, or asking again, takes it
  back, and a worker whose running layout has no asker left is ended (what still waits goes
  to a new one); a layout not answered within 10 s (forty times the slowest measured) is the
  failed state by the same path. The shape is a set: the same tasks and dependencies read in
  another order are one layout. The closed spikes' handoffs are one read for the key, in
  batches of `GET /api/messages`' 200, and folding or opening the key reads nothing again.
  React Flow's words to a screen reader (its node and edge descriptions, the minimap's and
  the handles' names, an edge's label) come from the page's dictionaries and say what a
  read-only graph can do. Every node is given where its handles are, so that React Flow draws only
  the nodes in view from the first draw on (it draws every node whose handles it has not
  measured). The wheel moves the graph both ways; pinch zooms. An address that names
  a task whose node is not wholly in view centres it. The agent's mark on a node is drawn
  for an agent among the intent's live agents (the agents read, R12), on a task that is not done
  or dropped; a task whose agent is closed shows none, and a done one shows none though its agent
  is open. "只看 feat/pdf-fonts 的节点" on the counts line comes with the counts
  (P2b); until then the picked entry is marked in the key, and the folded key says it.
- **The lines.** Solid is the main prerequisite, the first of the row's `after`, but never a gate put before the task (the gate's `blocks`); dashed is any other prerequisite or a line for a review, finding or input alone. That is all a dash
  says. The state of the work a line leads into is its colour and weight, as in the present page: under way, amber
  and twice as thick; finished, the water's colour; else neutral. **From a gate that waits for the user to a task under
  way** it is violet, for that work waits for the user; the task's node says so in the same colour ("waiting for you") and
  keeps the colour of its own state. A task not started yet has neither. Nothing on a line moves (21.4). A screen reader hears whether
  the prerequisite is the main one. "Legend", beside the goal, opens what the lines mean, over the goal: on a wide
  page in one line, clear of the graph; on a narrow one it wraps and may cover the graph's upper edge until it is
  closed. Esc or a press elsewhere closes it. Closed at first, and nothing remembers it.
- **The implementer's choice, adopted by the manager on 2026-12-14 after the review.**
  React Flow has its own React root so measuring its nodes cannot flush the channel's
  first display or register a sibling's size observers during the same resize delivery.
  React 19 commits every pending sync, continuous and default update of a root with a store's sync flush. React Flow 12 flushes its store in its node `ResizeObserver`.

### 5.1a A task's panel, under the graph

The picked task whole, in the middle column between the graph and the column's foot. It is
the present page's panel: the same order, words and marks, on what the new record holds.

- **Its place.** 55 % of the height under the line key until its upper edge is dragged (or
  moved by the arrow keys), then the height this browser remembers, for every task and
  intent; never under 236 px, and the graph keeps 120 px. The graph is not made anew when the
  panel comes or goes, and scrolls so that the picked node is whole in view in what is left
  of it. In one column (13) the panel is in the graph's place, with "← flow".
- **Its look** is the present panel's: a rounded frame in from the column's edges, the head,
  under it the harness and the model in a line that wraps.
- **Its head** has lines whose places do not come and go with what they say: the agent's mark (or the kind's icon),
  kind, agent and state, "blind" with what it means, "copy link" and close; the harness and
  the model (while it is under way what its agent runs now, once delivered what was recorded),
  what it was started with when that is another; its name, title, branch, and what it comes
  after, as chips; who made it ("you" or the agent) and when it was made, started and first
  delivered; and while it is under way, **the request its agent waits on**: "worker-3 asks to run a command · open the card",
  read from "needs you"'s own read and only for a request **of this task**: its agent's, with
  its card in this task's thread (an agent is blocked as a whole, and may wait on another
  task's); without one, **the gates it waits on** ("waiting for you: i14#8", each opens that
  gate's panel): what it comes after that waits for the user; without either, since when its agent is idle on it, in the words of its line (5.3). A task that was under way when it
  was opened keeps that line's place, and the height of its facts, when it ends. The first row
  is one line: a long agent's name is cut, whole on hover and on focus, never the controls.
  Only a gate that waits for the user has the violet ground and frame. When the panel is low
  the facts scroll in what is left, never the request's line; the texts keep 96 px.
- **Input**: the task's text, folded, with "show more"; for a review the task whose changes
  it looks at and the commit, and the files that task's commits changed (5.1b); what was **added to what it asks**, oldest first, each with who
  and when, never merged into the text, a long one folded; the finding that caused it, whole,
  by its name; a press opens its review with that finding unfolded.
- **Output** (the user, 2026-12-28): its commits (5.1b), then what was handed in, by its number and title ("d1 v1 Sign-in design"; the number alone in the font of code), a link, whatever the task's kind; a short
  note (1,200 characters and 12 lines at most, chat.md 4's beginning) stands under it, a long one is only the link. Beside a new version of a document, "based on d1 v1", a link to that. Several handed in at once: each so, one under the other. **The link
  opens a window**, the attachments' viewer's own (7.1), which reads the output whole (`GET /api/outputs/{id}`) with its files; one that cannot be
  read says so there, with "try again". Closed (its button, Escape, a press outside), it gives the focus back to the link; left by a chip in it, it
  does not; the attachments' viewer does the same. An answer to a gate is "d2 v1 Your answer to gate #6: …", on that gate, and comes in its
  parts: the result, the option picked, said to be in an agent's words, and the user's own words, or that there are none; never what the
  teamlead was told to do next. Then each check run, ✓ or ✗ (with "Passed" or "Failed"
  for a screen reader), its command and its result as they were given; one whose agent did not say has neither mark; **their files** (pictures small,
  others as chips) under the note, at the end of the check's line, in the unfolded finding and under a finding that caused the
  task, and nowhere in the conversation. A
  delivered implement task with no check says "No tests run". A review's starts with **its
  findings**, then the note, then the checks; before there are any it says "Not started yet.",
  "Nothing yet." or "No problems found.". Tests' start with their note, then what they found. A gate's before its
  turn says that it does not wait for the user yet; then it is as below.
- **What a task was given** is under its text, what it is to change with the rest, a link each, by its number and title, to its text; beside one whose document
  has a newer version, "v2 exists", a link to that, whose window stays at the version it was opened with: when the next one
  comes it offers "v3" in its head, in room kept for it, and only a press goes there; what a review reads apart, above its text. With none: "Given no output: the text alone."
- **A gate shows what it asks about**: the versions it was given (task-panel.md 2.15), before it waits, while it does
  and once it is answered; the answer never waits for one to be opened or read. With none it is a plain question, and nothing is said of it.
- **A gate is answered here and on its page** (5.4), with one draft and one answer, and nowhere else (W26). A manual test and a design confirmation
  without options ask for "OK" or "Needs changes" (「可以」/「要修改」, 「OK」/「要修正」).
  A manual deploy asks for "Done" or "Problem". The same words
  appear on each answer in the panel and when its numbered output is opened. The record and
  the message to the agent still use `done` and `problem`.
  "Needs changes" requires a note saying what to change, "Problem" one saying what went wrong.
  The hint names the result and says what to write. Files alone and a note left empty after
  chat removes what hides text (chat.md 3.2) do not suffice. "Add files", and files pasted
  into the note or dropped on the form, of any kind,
  each with a ✕, with the limits of a post (14.2); "Answer". The teamlead opens the files with
  `workriver output show`, as its own copies (machines.md section 6).
  - **One list of radio buttons for every gate, and nothing picked in a fresh form** (the user's decision of
    2027-01-01 for a merge, the same here for each kind: a refusal written into the note had been sent as the yes that
    was picked already). A choice that was kept is shown as it was. Until one is picked "Answer" is off and nothing
    else sends the form; what was put in is kept. Words in the note and nothing picked: the choices are
    marked as what is missing, by a field's ring, not by a sentence.
  - **A note that a pick needs is asked for at the press**, before the three seconds: nothing is sent and nothing
    held. The line that misses it stands under the field, in the words of the pick, and the field has the ring and the keyboard, so it
    comes into sight. The line goes as soon as the field has a text, or something is picked that needs none. Picking
    alone moves neither the keyboard nor the page: with the arrow keys one passes over "Problem".
    An arrow key picks on the list alone: one pressed elsewhere and still down as the keyboard comes to the list picks nothing.
  - **"Answer" also takes ⌘↵ or Ctrl+Enter** (7.1's key, on the button), from inside the form only. One press is one:
    what comes while a key is held down does nothing. In the panel its line stays in sight at the foot while the form
    scrolls, and what the keyboard goes to stops above it. When the form goes away under the keyboard, and when
    "Undo" does, the keyboard stands at what came in its place.
  - **A gate with options is a decision** (the user, 2026-12-26: «关卡给几个选项让你点 需要»): its options, an agent's
    words as text, with "say why" beside those that need a note; then, apart by a line as an option may have the same
    words, the page's own two: "None of these", "say what instead", and the last, "Problem", "say what is wrong". Each
    needs its note: what to do instead; what is wrong, or why it cannot be decided. While the pick needs no note,
    and before anything is picked, the field says "Add a note". **"Problem" is a result, not an
    option**: no option is picked with it, and its value in the list is one no option's id can be. Its kind reads
    "Decision", as "Question" is what an agent asks by message (8.4). Answered: "Chose:" and the option's words, or "None of these". A pick
    answers; it is not a go.
  - **A merge gate is a yes or a no** to the merge of one commit, never "done" or "problem", neither here nor in its
    node, its output or a card: two rows, each with what follows from it. A no needs its note. Above, **from the records alone**, which no agent's text
    can change: the branch and its base, the repository, the whole commit, the yes the user gave last before this
    answer, to another commit of the line, and the commits since it, the reviews and tests of this commit, the line's
    findings. A task is named there by its number, with its kind where the sentence does not say it (an earlier yes is
    the user's, of a merge gate), its title a press away: a title is an agent's words.
    **What goes into what is in the gate's own read, beside the commit**, for these facts and for the words of the
    yes: an intent's list read before the base changed, or not read, changes none of it. Under it, set apart as the
    teamlead's, the gate's text and its checks, which an agent writes too. That text, the checks and what was added
    are **whole, never behind "Show more"** as another gate's text is: a merge cannot be taken back, so whoever
    answers has had all of it before them, and the panel scrolls; a check that comes while it is open, the first one
    too, waits with the additions and by their rule. **The gate claims only what it knows**: under the commit stands "the head of its branch, as last
    copied", "the head last copied is another: …", or "could not be verified in the copy" for everything else (nothing
    copied, a copy that cannot be read, one of a branch or base the line had before, another than the commits were
    read from). A commit is a link to the code view, and the commits between two are named, only where that copy lists
    them; else "The commits between them cannot be shown." Both sentences keep the room of their longest, and commits
    that arrive later wait behind "list changed" (section 10). They belong to one comparison: another end is another
    list, drawn at once, and when the copy lists the two no more they go and leave their room, so that the answer does
    not move. **On a line that was dropped** the gate can still be answered, and both answers say that no merge of
    it can be requested any more: a request made before goes on (README 5.6). **An answer that came when the gate no longer waited** (`not_waiting`) says beside that that
    the team did not get it, and that to stop the merge the user tells the team in the conversation. While it waits,
    "No longer needed" is not offered: a gate dropped is as none (README 5.6), and a no is there for it.
  - **What is written is kept by task** while the page is open: closing the panel or picking
    another task loses neither the pick, the note nor the files. **Only the confirmed receipt of its own post, or
    "Discard", ends it.** Once the gate no longer waits (answered in another window, dropped, its intent ended) a
    timer still running ends and nothing more is sent, and what was being written stays under the answer that
    stands, to read, copy or discard, its files too; also after a lost reply and after a receipt that says not accepted.
    "Discard" takes that and nothing else: a gate known to be over before the panel has read it stays over.
  - **It can be undone for three seconds.** After "Answer" the answer stands in the form's place
    under "Not sent yet → Recorded" with "Undo" and "Copy message", and the page sends it when they
    are over; the panel may be closed. Undone, nothing was sent and the form is there with all that
    was in it. A page closed in those seconds has sent nothing. **Once sent it is not taken back**:
    "Undo" goes, the gate is answered and the teamlead told in one unit (inputs.md 2.2).
  - One answer at a time: the form is away until the read has the answer, found by its id, also
    where the answer was written and the read after it failed. It says "Sending…" while it is on
    its way.
  - **What is said of an answer is what is known.** One the service refused gives the form back as
    it was sent, with why. When no reply came back, or a fault, it may be recorded: the page says
    so and reads the gate, as a view reads (14.3, section 11: not in a hidden tab, again after no
    answer), and offers no other meanwhile. **A refused read** is shown with "try again", what was
    written kept. A gate **so read as answered or dropped is drawn as it was read**, with its
    answers and their files, whatever the panel's own read still has; nothing is said of the
    answer sent here, for whose it has cannot be known from its text. Only one so read as waiting
    takes another: a refused answer of this result and note that was not there before is this one;
    with none there, the page says that no reply came and that the task has no record of it, and
    the form is back.
  - Once an answer is recorded or refused the page holds no file for it but those in its form.
  - **Every answer written is listed**, oldest first: its result, when, its note, its files (they
    are the files of the message that tells the teamlead), what became of that message in section
    9's words, "Copy message"; one not accepted with its receipt's words.
- **A finding** is a row, as on the present page: grouped by level with each level's count, in
  the order they were numbered. Its chevron unfolds it (its whole text; while it is open, what
  its reviewer suggests and why; what happens if it is left; where; its files; what was added to
  it, oldest first, each with who, when and its files; the decision's note); a press on its name
  or its text picks it (3.3), which unfolds it too. Its name is its level and its place within
  it, `P2-1`, given by the service; it never changes, findings being only added. Ids in its text
  and in the note are chips. Unfolded, an open one has **the user's decision**: a note and a button
  each to accept, revise (off until there is a note) and reject, the reviewer's suggestion marked;
  one the teamlead decided has the same under "Decided by the teamlead. You can decide
  differently:", and one the user changed says what it was. What became of it: **open**, the
  teamlead's mark and "The teamlead decides", or in violet "Waiting for you" when the intent's
  findings are the user's and "No teamlead running: yours to decide";
  **accepted**, the agent icon (the agent that decided, by name, on hover and focus), "Accepted by the teamlead" ("by you", with no icon, of the
  user's), and once it caused any,
  "Leads to" with **every** task it caused, each by its name and state, a link; **revised**, the
  same with a pencil and "Revise"; **rejected**, its text quiet and struck through;
  **deferred**, its text quiet, a clock. Before it stand its number in an outside tracker, a chip
  (a link only to an address of the web), and of an open one "Suggests accept". How many
  additions it has stands beside its text. Under a task it caused, what was added to it is
  listed. What became of it has half the row, or a line of its own where the list is narrower
  than 640 px, for every state, and scrolls sideways when long: a decision or a new task moves
  nothing. A task the list does not hold keeps its place by the start of its id ("not here");
  while the intent's tasks are not read it is a link still, and when that read failed the panel
  says so, with "try again". A picked one has the ink mark (section 4), never violet; led to
  again ("see the finding"), it is unfolded and brought into view again. The thread there stays
  only when it is that review's: from workriver's notice in the thread of a task the finding
  caused, the review's own thread comes with it.
- **Input and output** stand side by side from 560 px of the panel's own width, a review's
  output twice as wide as its input, else one under the other. One under the other, an
  addition that comes while the panel is open, to the task or to a finding that caused it, waits
  behind "1 new addition", in a place that was there: nothing below it moves (10). With several causes it waits so
  at any width, and in an unfolded finding too, with a decision made meanwhile (task-panel.md 2.11). A delivery note that comes does move the checks under it.
- **The user's acts on it** (W38, W39) are at its foot while it is not done: "Add to what it asks" and "No longer needed",
  the second not on a merge gate that waits (above).
  A task dropped says who, when and why between the head and the input; one dropped while its panel is open says it in the
  foot, which stays, in one line of text: nothing moves. Each is offered while its rule takes it, by the task's state, the
  intent's and its team's (an addition to a finding always; in an abandoned intent no gate is answered). What the user
  writes, its sending and what came of that are the page's, by task or finding: while it is sent nothing of it
  changes, a panel closed and opened again shows it as it stands, and a success clears what it sent.
  When the task or its intent ends elsewhere, what is being written stays in its place: the field with its focus and its files,
  read-only, with why it cannot be sent, "Copy the text" and "Discard"; a drop not sent yet is taken back into it.
  Nothing of its row changes its place: a control that is over leaves its room, also the closed "Add to what it asks" beside
  a reason being written, and a reason has a line under it from the start for what comes to be said of it. A gate's answer
  is kept the same way when its intent is abandoned: its note read-only, no result, file or sending. What is
  still in its three seconds is the page's, not its form's: once any read of the page shows that its task, the intent or
  the team has ended, it is taken back, with its panel open or closed; one on its way is left alone. Only an
  end does it (a gate answered or dropped; a task done or dropped; the intent done or abandoned; the team finished,
  for a drop also stopped), never a state that can come before: the list may still say "todo" of a gate that already waits.
- **In a low panel** what scrolls gives way: its facts, then a drop's words and the input and output, each to a least that
  is still there, and last the foot, which scrolls. Lower than all of these together, the panel scrolls: no control is out of reach.
  What stands over the graph (a goal unfolded, a team's end) can leave less than the panel's and the graph's least height, also in
  one column: then the whole column scrolls.
- **What it reads**: `GET /api/tasks/{id}`, again on a `work` or an `inputs` notice. Ids in its
  texts are drawn by that read's names; a blind reviewer's read has none, and no cause, so
  they stay as written (3.4). A task the reader may not read, or of another intent, says "not
  here" and nothing of it.

### 5.1b A task's commits, and a commit of no task

- **Whose a commit is**: the `Task:` trailer is optional. First take the task it was linked to by hand, where that task's line has it (of a line that was not read, as a closed one is not
  for the flow, the link is taken as it is); else the one its message's trailer names, `Task: i14#9`, in the
  line's own intent; else no task's. A merge that names no task is not counted among those: git writes its message, and
  each merge of the base would be one. The page works it out from the tasks' rows (`linked`) and the
  commits read (`task`), so a link shows with the tasks' read, and no git is run for it: one rule for the flow and the panels.
- **In the panel**, at the head of Output, the oldest first: its subject, how many files, lines added and removed; "linked by hand" and
  "Unlink" of one that was. In the Input of a review, the files the reviewed task's commits changed, each once, merges aside; none
  while the review is open: "No changes yet", said by the counts of what was read last, whatever waits behind "list changed" or
  has a path left out (then "…"). A line the service refuses says that its commits could not be read, never that there are none, in
  the panel of a commit of no task too. One with more commits than are listed says so under its task's. A commit linked to a review stands in that review's own Output.
- **They move nothing** (10): the panel waits for them, 2 s at most, before it is drawn. One that comes after that, over what was handed in or in a
  review's Input, waits behind "list changed" (10), in a place that was there.
- **A commit of no task has a node** in the flow: dashed, its id's first 8 digits, its subject, its branch, and what it is (the user, 2027-01-01). **Red, "Unregistered"**,
  a gap to close, only once a task of its line was handed in (`delivered`) and none is under way (`doing`); **before that grey, "Commit"**: where nothing is handed in it stays so.
  A review and a gate hand in no commits and do not count. The node, the small map and the panel's head read one answer (`intents/commits.ts` `looseOf`); before the tasks are read the head has no word. It has no
  line to a task and is not laid out with them: these nodes stand under the tasks, or at their right when the graph is higher than wide,
  and no task moves when they come. Picked, its panel says that its input is unknown and has the choice of a task of its line,
  gates aside (W40); once it is one's, that task stands there, a link, its head is "Commit" and no gap is named. Its conversation is the channel's.
- **What is read**: `GET /api/lines/{id}/diff?patches=no` of each open line, one after another, when the flow opens,
  on a notice of `code` or `projects` (14.3), and when a line comes or changes its branch or base; of a closed line, by the panel of a task
  on it. It is the data service's copy, as in the code view, whatever machine the line is on ([machines.md](machines.md) 5): a commit
  is there once its turn has ended and its code arrived, and **a line merged keeps the commits it had**, for the copy keeps the last ones with a change to show
  ([machines.md](machines.md) 5.5). Commits made and merged between two looks of the machine are not among them.
- **No code of a line has arrived**: the Output of an `implement` task on it, and the Input of a review of a task on it, say what the code view says in the code's place
  ([machines.md](machines.md) 5.6), never that there are no commits. The Output of any other task says nothing of it: it is not to change code. Commits of it are shown as any. Over what was handed in or in a review's Input the room of those words stays until the commits that came are taken; what is said in it is by
  what was read last ("No changes yet", or nothing).
- **Linked before it arrived** (the user, 2026-12-29): a commit's full id is recorded though the repository's copy does not have it, unchecked, and
  the command says so. One the copy has, by whatever line, is checked, though the task's own line has no code yet. The page shows only commits a line has: once it arrives it is the task's; an id written wrong shows nowhere, and the commit that was
  meant stays of no task.

### 5.2 Code (decision 128)

The present code view, reused for a line:

- **A line picker** at the top: the intent's lines, in the line key's order, each by its branch
  and repository ("feat/offline-ui · app"), a closed or dropped one with its state after it; the
  first open one is shown first, unless the address names one (3.3). An intent with no line yet says so.
- **What is shown**: the line's change against its base (`base...head`, as today's unit
  change), or one commit of the line (a commit picker: "the whole line" or each commit,
  newest first). The file tree of changed files on the left ("only show changed" always
  on: the whole repository's tree is not readable in N4), the diff on the right, as
  today: the tree toggles, is filtered, sticks while the diff scrolls. The picked file is
  drawn with the ink mark (section 4), not in violet as today. The diff is one windowed
  list of rows of one height (a file's head, git's lines about it as written (a mode, a
  binary file) or why it has no lines, git's hunk heads, each line with its old and new
  numbers and git's "\ No newline at end of file" after a line it follows, on its side (a file
  that only gains or loses its final line feed shows that), the lines not shown between them; a file's patch the reader does not account for
  whole, its lines as plain rows and nothing else),
  never wrapped: **a long line scrolls the diff sideways**, the list as wide as its widest
  line, its height known (`fixedItemHeight`), never measured. The next page is read as the
  list nears its end; a file picked in the tree is shown alone (below), read up to a page at
  a time when it is not read yet. Every text of the repository (names, subjects, lines) is
  drawn as text nodes through `visible`; a path (the tree's names and their labels, a file's
  head) through its strict form (`visibleStrict`, no emoji exception).
- **Measured** (perf/code.perf.ts, perf/idle.perf.ts): a file opened whole, five fresh
  readings each after three not counted, in alone, `small` data, the service a debug build;
  the median and the most, Chromium then WebKit (2026-12-11, not coloured; 10 cores, load 137
  and 100, so slow). A file just under 512 KiB (9,400 lines; the answer 536 KB): the service's
  answer in 162 / 252 ms and 242 / 415 ms; the press to every line a row and drawn 213 / 293
  ms and 286 / 471 ms; a jump to its end drawn in 34 and 38 ms; no task over 50 ms
  (Chromium; WebKit does not report them). A file just under 128 KiB (2,300 lines): 144 /
  176 and 251 / 265 ms; 185 / 216 and 289 / 305 ms; 33 and 37 ms; no task over 50 ms; load
  134 and 99. Left idle in WebKit with that file shown whole and lines picked (measured while
  the code was still coloured, which only adds to it): 0.2 % of one core (the method's floor,
  a blank page 0 %, an animation 8.1 %), no request; load 57 to 7.
- **Words that differ**: a removed line and the added line it pairs with (inside a hunk, a
  run of removed lines directly followed by a run of added lines, the k-th with the k-th)
  have the words that differ marked in their line's hue, stronger (the tone an output's diff
  marks words with). jsdiff's word diff of the two lines, computed when a line is drawn and
  bounded by sizes alone: a line over 500 characters, or two lines more than 100 edits apart,
  get no marks, and two lines with no word in common none either.
- **Colour**: **not coloured; decided 2026-12-11.** A line's code is its text, one text node,
  in the ink on its line's tint; the words that differ are marked (above). Colouring by a
  file's language was built and removed: a parser's work on a file an agent wrote is not
  bounded by any count of its steps (measured, 10 cores: a step's cost grows with nesting,
  and one step can scan the rest of the text, so an unclosed opener repeated, `/*` over
  50 KB of JavaScript, took 96 s within 60,000 steps; Lezer's parsers and CodeMirror's stream
  modes alike), and colouring is drawn with the rows. It is looked at again after the
  cutover.
- **One file alone** (the user: «看单个文件»): a file picked in the tree is shown alone, read up
  to first when it is not read yet; its head (state, path, counts, "changes | whole file")
  stands above its lines with "n of N", "previous file / next file" (J / K, 13) and "all
  files", which gives the list of every file back at that file. **The list of every file is
  shown first** (a small change is read fastest that way); the last choice holds for the
  next reading while the page lives, and is not stored.
- **Lines not shown** (the user: «看单个文件；展开文件看上下文»): in a file changed in place,
  a row between two hunks, above the first and below the last says how many lines it holds
  ("21 lines not shown", "lines below not shown" while the file's end is not known) and
  "show", which shows all of them; a gap of more than 200 lines also has "show 20" from
  either end, the rest staying hidden and counted. The file's head has "changes | whole
  file": the whole file is every line with the changes where they are, and "changes" gives
  back what was shown. **One read per file**: the first "show" or "whole file" of a file
  reads it whole in the reading's snapshot (14.1, `lines/{id}/whole`); every later one draws
  more of what it holds, with no read. A file whose lines are not all text says so where its
  lines would be ("not all text: not shown whole"): a file with hunks is within the size limit
  of a text, and its whole is read within the same, so a whole not given is one whose text
  outside its hunks is not UTF-8; a failed read says why with "read again". Revealed lines have both numbers and are
  picked, added and copied as a hunk's are; a pick may span a hunk and revealed lines, and
  stays on its lines when more is shown. An added or deleted file is whole already: no gap,
  no choice on its head.
- **Read when shown** (R17): what is shown is never replaced on a change notice, on the
  stream's return or by a timer. Under the pickers one line of a fixed height says when the
  reading was made ("read 14:02"), and "read again" reads it afresh. **On its left it says that
  newer code has arrived** (the user, 2026-12-26: say so and leave the reader's place; built
  2026-12-29): the copy's pair of commits is another than the reading's. Nothing moves, the
  picked lines stay, and only "read again" shows it. **What else may keep the code from being the
  newest is said in the same place** ([machines.md](machines.md) 5.6 has the sentences and which
  is said first): the machine cut off, removed or too old, the last copy failed and why, the
  line's branch or base changed. A text longer than its room is cut, and whole on hover. Where the
  view is under 560 px wide the line is two, always: what is said above, the count of files, the
  time and "read again" under it. **After "read again", or "try again" of a failed read, what
  there is of the line's code is asked once more**, when the code has answered: the copy can have
  changed with no notice yet.
  **Where no code had arrived (`diff.not_arrived`) it comes by itself**: what there is of the
  line's code (`GET /api/lines/{id}/code`) is read when the line is shown and again on a notice
  of `code`, or of `projects`, which a machine's connection gives; and once it says that there is
  code the diff is read, once for each such answer; a read of the diff that got no answer is made
  again in the same way, when the stream is back. Until then the sentence of 5.6 stands in the
  code's place, not as a failed read.
- **Picked lines** (a press on a line's numbers, a drag over the numbers, Shift and a press
  to extend from where the pick began; a pick stays in one file; dragging over the code
  selects its text as a page does), framed with the ink mark (section 4). By the keyboard
  (13): a line's numbers are a named button and the diff is one tab stop among them; the
  arrows move between lines, Enter or Space picks, Shift with either extends, Esc clears,
  and the pick's buttons are the next tab stops. The user's input on the
  third draft: «代码的已选中做成只有选中的时候出来的悬浮按钮». There is no fixed bar: **while lines
  are picked, and only then**, a small floating button group stands next to the picked
  lines, at the right end of the last one: "add to message" and "copy". It goes away when
  the pick is cleared (a click elsewhere, Esc) and moves with the lines when the diff
  scrolls. "Add to message" pastes them into the input box of the open conversation (7.1)
  as text and clears the pick; with no conversation open, "copy" alone is shown. "Copy"
  copies the same text: the file as a code span (a line break in its name written as its
  symbol, ␊ or ␍, so the span stays one line) and the lines' numbers now, then a fenced
  block whose language is the file's extension; with a removed line among them, a `diff`
  block that keeps each line's mark; removed lines alone are named by their numbers before
  and "(removed)". A file's own "add to message", in the file tree's row menu, pastes its
  path alone (and "copy the path" beside it).
- A manager never reads code (R17); the user does.

### 5.3 Agents (decision 128)

The intent's agents, and one agent's output beside its line.

**The list** (R12), on the left part of the middle: the teamlead first, then the workers by
name; each a line: the agent's mark, its name, its role (teamlead, worker, blind worker),
its state in words, **its start number** (`agent.generation`, the count of its starts; decision 186), and its actions. On hover or focus: its harness, the model asked and
what it really runs (`runs_model`, `runs_version`; "not reported"), the session mode it
reports when it reports one (`runs_mode`), since
when. Agent rows already have "copy id". The remaining "copy id" buttons are due after the
cutover (section 8). Clicking the agent row shows its output beside the list. **As built (P5)**: the facts are
the name's hint, on hover and on keyboard focus, beside a "copy id" button on the line (the
manager's decision F); the service gives no `runs_mode` yet, so none is drawn. The closed
agents are folded under the live ones, read with the conversation's names, not again (the
manager's decision of 2026-12-10, replacing decision A's "read only when unfolded": the page
reads them once for the conversation it shows, and the fold only hides them); an agent the
address names that neither list holds (one closed while its output was open) is read alone,
so its output stays open.

**The line's state, the first row that holds** (data.md `agent.state`; sidecar.md 2.6,
2.7, 6.1, 6.4):

| # | Situation | The line says | Colour | Actions for the user |
|---|---|---|---|---|
| 1 | A close accepted that cannot complete: the sidecar does not answer (no binding for 45 s while its lock is held) | "closing: it cannot complete: its sidecar does not answer" | orange | "end processes" (below) |
| 2 | A close accepted that cannot complete: the sidecar is gone and its harness still runs | "closing: it cannot complete: its harness process is still running" | orange | "end processes" (below) |
| 3 | A close accepted that cannot complete: `starting` past the launch deadline, and its machine cannot end the sidecar ([services.md](services.md) 6.2) | "closing: it cannot complete: it did not come up" | orange | "end processes" (below) |
| 4 | A close written (the fence) that has not taken effect: its delivery `waiting` or `begun`, also while the row already says `closed` | "closing…", with the close's state (section 9); while `starting`: "closing…: it closes as soon as it has started" | amber | none |
| 5 | `closed`, and its close's outcome lists processes still running | "closed; N processes are still running", with the list (the rule for those with no marker, below) | orange | For a manager or a teamlead, "start again" under the same conditions as in row 6. For all roles, "end processes" (below) |
| 6 | `closed` | "closed by you / by its teamlead / by workriver". **With start number 0** (a role's row never started, [data.md](data.md) 6.1) the line says no state: nobody closed it, and the 0 beside it says that it never started (decision 186: no word and no state of its own for that) | neutral | a manager: "start again" (W6, the project open). A teamlead: "start again" (W13) **only while its team is neither `finished` nor `stopped`** (permissions.md W13; the same condition as row 11). A worker: none, and nobody else can either: "it stays closed" |
| 7 | `starting` | "starting" | amber | close |
| 8 | `lost`, no binding for 45 s while its lock is held | "its sidecar does not answer" | orange | close |
| 9 | `lost`, the sidecar gone and its harness still running | "its sidecar is gone; its harness process is still running" | orange | close |
| 10 | `lost` | "not heard from since 14:02" | orange | close |
| 11 | `stopped` | "stopped: <why>" (`start_error`, or the harness's end). workriver's own reasons are said in the page's language, by their kind and values ([data.md](data.md) 6.1); what the program itself said is its own words after "the program reported:"; the system's own errors, and a record from before the kinds, stand as they were written. The intent's row and "needs you" say a reason the same way. For a stopped manager show a failed start on the machine where it was claimed. After a move away, Close still applies, without a sweep on either machine. For `harness_error` name the agent, machine (by name, falling back to its id) and harness, distinguishing "has not been added" from "was not found or cannot be run" in the page's language | neutral | a manager: "start again" (W6). A teamlead: "start again" (W13) **only while its team is neither `finished` nor `stopped`** (as row 6). A worker: no button; "its teamlead can resume or replace it". close |
| 12 | Its harness cannot be used, the quota used up: `unusable_reason` `quota` (a fact on the row beside its state, not a state: [runtime.md](runtime.md) section 6) | The state's own words, and beside them "waiting for quota, since 14:02", as 12a: "idle since 14:05; waiting for quota, since 14:02". While a turn runs (the sidecar's try of a waiting message, [delivery.md](delivery.md) section 5) the state is `working` as for any turn, with the fact still beside it | neutral | close |
| 12a | Its harness cannot be used, the sign-in expired: `idle`, with `unusable_reason` `sign_in` (the state word is `idle`, and the fact is shown beside it) | "idle since 14:05; its sign-in expired, since 14:02"; while a try's turn runs, as row 12 | violet | close |
| 13 | `blocked` | "waiting for you" (an approval or question is open) | violet | stop turn; close |
| 14 | `working` | "working, turn 7" | amber | stop turn; close |
| 15 | `idle` | "idle since 14:02"; while its harness still runs commands, "idle since 14:02 · background command running: “Wait five seconds”" (below) | neutral | close |

Rows 1 to 3 and 8 and 9 come from the observations the agent's machine service sends
([services.md](services.md) 5.2), on every machine alike. **Under any row, while the
agent's machine is cut off**: "machine cut off since 14:02", in orange, the time it was
last heard ([services.md](services.md) 6.3), and "desk-mini cut off since 14:02" when the
row also names another machine, the one its start stopped on (row 11); the row above is the last state known (an
agent whose sidecar had a binding is `lost`, every other keeps its state). Under any row,
a start with leftovers of the start before adds "N processes of its previous run are
still running", counted from the recorded outcome of the sweep before that start
(`alive` and `unverifiable`), never from a scan; the live list is read when the agent's
output view opens, and they are ended there (below). "Start again" on
rows 6 and 11 is refused for a project or an intent whose machine is removed: the line shows
the way out in the button's place (section 10). An agent closed by the removal says "its
machine was removed" (row 6).

**What an idle agent runs in the background** ([sidecar.md](sidecar.md) 3.3; `background`,
14.1). Row 15's words then say how many commands its harness runs, and the first one's text: with
several, "idle since 14:02 · 3 background commands running, first: “Wait five seconds”". It is
display only ([runtime.md](runtime.md) section 6), and does not say that the agent waits for them.
The same words stand where the left column refers to the manager and in the task's panel
([task-panel.md](task-panel.md) 2.2), each in the one line it has, whole in that line's hint.

- **The number stands before the text**, so that it stays in view: at the list's narrowest width,
  beside a dated time and "2 more", up to two digits are drawn whole. A longer one may be cut, the
  ellipsis right behind it.
- The text is another's: made visible as a command is, and kept between its quotation marks
  whatever its direction.
- **A change while the agent is idle is on the page after about half a second**: the sidecar says
  it within 300 ms, and the page then reads, at most once per 0.2 s (14.3). It takes longer while
  the service is busy. No faster way is made for it.
- When it is not known, the line says plain "idle since": its sidecar's connection has ended or the
  data service has just begun, until the sidecar says it again.

**What could not be checked at close** ([sidecar.md](sidecar.md) 6.3 and 9).
Only when `closed_generation` equals `generation` and `close_outcome.incomplete`
is nonempty, the line adds one orange fact, "could not check at close", followed
by all entries in order. It appears even when both `alive` and `unverifiable`
are empty. The state, process count and actions stay the same. A new start
leaves this fact behind even if the record still holds the previous outcome.

**The list holds still** (the user, 2026-12-25; the rule is section 10's). Every line has the
same four rows of one text line each, whatever its state (113 px at the default width; where the
acts take two lines, they do on every line):

1. Its mark, name, role, start number; "copy id" on hover.
2. The state's words, in their colour, cut with "…". At the right end, "1 more" ("还有 1 条",
   "他 1 件") counts the facts the next row leaves out. The count stays whole. Hovering
   over it shows just those facts in order.
3. What to know, from the left:
   - **How the user's last act on the line ended**, when it did not do what was asked: "not done"
     (orange: refused, or a stop or close that ended without effect), or "turn 7 ended" (ink: the
     turn to stop had ended by itself, which is no failure). It goes with the next act. Then
     "may be stuck". Neither is ever cut or counted among the omitted facts.
   - One more fact, cut, in this order: why the act was not done; what could not be checked
     at this close; a stop or close not delivered because the agent cannot be reached; held at
     an unconfirmed message; the machine cut off; the harness cannot be used; its file is older;
     leftovers; another stop or close; the note; blind.
   - In its own place at the right end, "3 waiting".
4. The acts, each always in its place: close, stop turn, start again, end processes. One not
   offered is not drawn and takes no focus and no click; its place stays empty.

What is cut is whole in the hint of the name (hover and focus) and in **the state block** at the
head of the agent's output: a row for the link to the message it is held at, then the facts in
three lines that scroll by themselves and take the focus (Escape gives it back to the name). The
link keeps the message it was drawn with; "redraw" beside it takes the new one. Why the message
last asked for there could not be opened is said first among the facts, until the link is used
again. "Copy details" has its place in the link's row: one button, for every refusal shown among
the facts, in their order.

One quiet live region says, with the agent's name, a "not done" with its reason, a "turn 7 ended"
and a "may be stuck" when they appear; and for the agent whose output is open its whole text when
a fact changes, not when only a counted time moves on. Of an idle agent's background commands it
says how many run without the first one's text, and another text alone is no change.

The two groups, live and closed, **keep their agents and order while the view is open**, each
agent with its state as it is now: one that closes stays among the live, one that starts waits
behind "list changed (2): redraw", at the right end of a row over the lines that is always there.
Its number counts the agents that would come, go or change group; with another order alone it has
none. "closed (6)" counts the lines drawn.

**What waits for the agent, under any row** ([delivery.md](delivery.md); read with the
agent, section 14.1). Facts of the line's third row and of the state block (below), each
shown only when it holds:

| Holds | The line says |
|---|---|
| A message of this agent is `begun` and its evidence has not come: the model's first output after it ([delivery.md](delivery.md) section 5; no time ends it). The time is counted from when `begun` was recorded | "held at an unconfirmed message for 6 min", the link to the message in the state block: a fact, shown from the first second in ordinary ink (decision 137). **Past 30 s unconfirmed, an orange "may be stuck" before it, whole "may be stuck: stop its turn or close it"** (decision 149): a hint, nothing is done by itself. **It is shown only on the agent's line**; the user's message shows "in progress · N min" and does not turn orange (the user, 2026-12-13: «保持现在这样», asked again because no answer of the user's was found for the note of 2026-12-10 that placed it). 30 s is the manager's estimate, measured again when N2.4 has the real Codex, with how long the model's first output takes ([delivery.md](delivery.md) section 10). The user's close ends it; a stop of that turn waits ("not delivered", waiting) until the harness names the turn, and is then carried out (decision 137) |
| Deliveries wait for it | "3 waiting", which opens the waiting list (below) |

**The waiting list** (the user, 2026-12-02: «行»), at the top of the agent's output view, folded to its
count: everything that waits for this agent, in the order its sidecar will take it in
([delivery.md](delivery.md) R4: the order number, then the written number). **The list is not a
reference: it is the one place of the order of what waits for this agent** (section 3.2).
Each row refers to its thing in one line (its kind: message, answer, stop, close; who sent
it; the first line; a click goes to it in the conversation, where it is (7.2), and a refusal is said
in its row) and shows how long it has
waited beside it. Opening a message and taking it back are apart: neither holds the other back,
nor clears what the other was refused. **As built (P5)**: the list scrolls within a bounded height (30 % of the
window), so the output below keeps its room; it is not windowed: on the `year` data (seed 1,
served) the longest list of its 203 live agents holds 6 (a teamlead's), 108 hold one, 73 none. "Take back" is drawn as the
service gives it with each row (the rule of a message's state, 7.1): the button while it is
offered, "take-back asked" once asked, "came too late". **No row carries a place number** (no "1st"): the list is sorted in the
order of handling, nothing more (decided by the user 2026-12-09). A waiting message's place
is said beside it in the conversation, for messages only ([delivery.md](delivery.md)
section 9; section 9 here). Its one action is "take back", on a waiting message the user wrote
(decision 111). Starvation is not handled (decision 109): this list and
the message's own place are how it shows.

- **Close while starting** (decision 86): Close is not disabled. A launch that then fails
  settles the close: "closed".
- **Stop turn** asks nothing. It names the turn the line showed (start number and turn). It
  is a delivery (order number 200): it goes before any waiting message, while that
  turn runs and the harness has named it (decision 137: until then it
  waits, and the agent's line says what it is held at). With no result yet, waiting or in progress, it
  reads "stopping…" while its agent runs and can be reached. Once the agent has stopped, closed, been lost or been started again, or its machine is cut off or removed, the stop may never have a result: it reads "not delivered" or "in progress", as its record has it. A stop whose turn had already ended: "not delivered: that turn has ended".
  A stop reads "stop sent" when its interrupt was written or its turn has ended: the words say what the record holds; whether the turn ended is the agent's own state, on its line. After the stop the agent takes the next waiting thing by
  the ordinary rule (decision 110): if the user wrote meanwhile, that message comes next;
  if not, what waited goes on. The stop asks nothing. **Its hint** (the user, 2026-12-02,
  «按你的»): "只停这一轮；等着的消息会接着给它" is not a fixed text beside the button; it is the
  button's hint on hover and on keyboard focus, and **only while something waits for that
  agent** (its waiting list is not empty, 5.3). With nothing waiting the button has no
  hint, but the one that says why it is not available (10).
- **Close** asks once. For a stopped manager now assigned elsewhere, say the processes
  stay on the original machine and can be ended from that machine's card. W2a warns
  of this before the move, including the choice to close first. The user's close
  and the system's close on archive each account for this dead generation in the
  close write, without a sweep or a claimed outcome. Back on the original machine
  with no intervening start, the ordinary sweep applies again.
  For an ordinary manager or a teamlead: "Close it? Its turn is stopped and its
  processes are ended. It stays closed until you start it again." For a worker: "Close
  worker-3? Its turn is stopped and its processes are ended. It stays closed: nobody can
  start it again. Its teamlead can start another worker for the task." (permissions.md
  T17: a worker is resumed only when it is `stopped` with no close accepted.)
- **End its processes** (decision 95, W30). **One rule: a process workriver can name has
  an end button, wherever it is listed.** An agent's processes are listed, and so have the
  button: rows 1 to 3 and row 5 ("end processes" on the line, which opens the output), and its
  previous run's leftovers under any row (in the output view, where the live list is read). The machine's leftovers (6.2) follow the
  same rule. The button lists the processes the read found (pid, started, command, how
  tied) and asks once; it is a sweep of the list it was opened on. After it on rows 1 to
  3, the agent is `closed` and stays so; row 6 applies. **As built (P5)**: the button on the
  line opens the agent's output, where the list is read and "end these N" asks once with it; each process then says its word from the sweep's receipt.
- **Every process listed can be ended**: the read lists only what workriver can name, by
  its marker or by the record its maker wrote (`found: record`, the harness a sidecar that
  is gone left: rows 2 and 9), and the service ends both alike (sidecar.md 6.4); the page
  does not decide again which it can end. A process without a readable marker and no record
  (sidecar.md 6.1 step 7) is not listed. The button counts them all ("end these 2").
- **A stop's and a close's state**: they are deliveries (decision 106). The line, or its state block, shows the
  user's own stop or close that has not ended, and the last that ended, each with its
  words (section 9; read with the agent, section 14.1). No "take back" for them (decision
  111). One that did not get through also brings a notice that @s the user (section
  7.2), except for a stop whose turn had already ended.
- **A blind worker** has the fact "blind" with "made for i14#5" until delivery, then
  "delivered; kept for questions until its teamlead closes it". Once closed it keeps its
  role but this fact leaves the line, its count, the hints and the state block.

**The output** (R13), beside the list, for the agent picked:

- At its top, above the record and drawn by the page: the state block (above), the agent's task (its chip) or "no task" (the manager's decision E: a blind worker's one task whatever its state; else the intent's task whose agent it is, `doing`; else "no task"), then its processes, then the waiting list folded to its count (above).
  The processes come before the waiting list so their buttons stay in place when the waiting
  row appears or goes away (the user, 2026-12-20). The page reads the processes (pid, started,
  command, how found) from the agent's machine when the view opens and by "read again" (never
  polled). **When the agent has started again since** (its start number is another than when the
  list was asked for), the list stays as it was read, says "previous start" beside its count, and
  cannot be ended, nor confirmed in a question already open, until "read again" draws the present
  start's (the user, 2026-12-29): other rows would move the output under them. The mark's room is
  in the head at every width, on a row of its own where it is narrow, and empty on a list of the
  present start; meanwhile a process does not say "its run", whose room stays. A failure for this
  agent puts the amber note that the list is incomplete here, even with no process listed. Another agent starting or closing does not (the user,
  2026-12-21). A failure whose owner cannot be known puts the note on every agent's list.
  Its text stays with the machine's leftovers (the manager, 2026-12-22).
  While that machine is cut off, "the machine is cut off" in their place ([services.md](services.md) 6.4).
- **The output comes from the data service** ([services.md](services.md) 6.4, 8.1).
  Windowed, read from the end in pages (at most 500 rows or 4 MiB), older on scrolling up,
  new rows read after the last position the view has when an output notice comes (perf.md
  item 14). While the agent's machine is cut off, the output is shown up to the last row
  that arrived:

  | Row kind | Drawn as |
  |---|---|
  | `prompt` | "prompt", its text folded to its first lines, and the message it came from (a link) |
  | `message`, `delta` | The agent's text as Markdown, as it wrote it: a full id stays a full id, never a chip (section 3.4: the output is the record); deltas of one item joined into one growing block. A delta joins the block, and the part of it, its text is a piece of ([sidecar.md](sidecar.md) 4.3, `of`): a message's, a reasoning's (folded), a tool's output or a tool's input (plain; a tool's input as it streams until its started row gives it whole). An item is the harness's name and is not taken to be unique beyond its turn: the rows of an item belong to one turn of one start. `of` is our own record, one of four (the page's `DeltaOf`); a delta of none or of another fails at once, and each producer's test (both adapters, the fake harness, the seed) reads the page's type |
  | `reasoning` | "thinking", folded, its deltas joined |
  | `tool` | **Two rows in time order, its start and its result, each where its record lies**; the live text of a reply being written is kept, shown at the newest (the user, 2026-12-12: «a（两行，保留逐字显示）», after seeing both; it replaces the mock of 2026-12-02 with one box per tool). The start shows its kind (command, file, MCP, web, other), title and input (a command line as the harness gives it; any input that is not a text as its JSON text). **The manager's reading** is that a file change's diff supplied at the start stays on the start row while there is no result, even while awaiting approval or after an interruption. Once the result arrives, only its row shows the diff, using its own patch if supplied and the start's otherwise. The result gives its title, exit code or “completed”, and the output folded to 12 lines with "show all", as it streams until its end gives it whole (an output that is not a text as its JSON text); a file change's diff read by the page's own reader (`lib/patch.ts`, as the code view's: cut at line feeds alone, each hunk as many lines as its head counts, so a file's text never becomes the diff's structure; each file under its names, decoded from git's C-quoting, with git's lines about it as written: a mode, a rename or a copy and its similarity, a binary file), or as raw text when it cannot be drawn (the user's decision of 2026-11-29). **The reader accounts for every line of the patch or reads none of it**: a row beyond what a hunk counts, a backslash line that is not git's "No newline" right after a line (git's is drawn after its line, on its side), a line of no kind, names git's lines of one file disagree on (a binary file's line among them), a quoted name whose bytes are not UTF-8, a binary patch's data, a patch framed with CR LF: the whole patch is plain text, so nothing of it is left out on a card the user approves on (a property test on git's own patches of hostile text and of every kind of change, `lib/patch.git.test.tsx`); at the start of a running command: "running for 2 min" ("less than a minute" under one), counted on the page's one minute clock (the manager's decision D: no seconds timer); one whose turn ended without its end: "its end was not reported". With a result or while catching up the start says “started”. Each row has its own frame. The manager's reading: live input, output and reply text follow the newest record until their own record arrives. Only the turn that ends closes its open tools and keeps its interrupted fragments before its end. If the start died without a turn end, its unfinished tools show no end and its fragments stay before the next start's first row (the manager's reading) |
  | `request`, `settled` | One line: the request's kind and summary, its state, a link to its card in the conversation (**as built, P5**: no link yet, the manager's decision 3) |
  | `turn` | A divider: "turn 7 started" / "turn 7 ended: finished / interrupted (stopped by you)"; with `why` `failed`, "turn 7 ended: failed" (the error stays in its notice row); the usage when given, and "the turn's diff" when given (**as built, P5**: "interrupted" alone; whose stop it was is not drawn, as the line holds only the last stop) |
  | `unusable`, `usable` | "quota used up" / "the harness's sign-in has expired", by the reason; "the harness can be used again" |
  | `notice` | A quiet line; amber where `level` says so |
  | `compacted` | "the harness compacted its context" |
  | `stopped`, `closed`, `launch` | One quiet line each |
  | `state` | One quiet line: the state; a later report of the model (a `runs_model` with no `session`, sidecar.md 4.3) as the model |
  | `other` | "a frame workriver has no kind for", folded, as text |
  | `frame` | Not drawn |

- "The harness's own frame" on a row (decision 98) reads that row's `raw` **from the
  agent's machine**, and only while that machine can be reached; while it is cut off, "the
  machine is cut off" ([services.md](services.md) 6.4, 8.2). A machine that cannot
  read the file (including a link or pipe) reports `machine.read_failed` (503).
  A missing original is `output.unavailable` (404). A row without a frame says so
  on a successful read. The page reads once on request, with no automatic retry.
  It shows the frame as text. A `delta`
  row has none (decision 99). The sidecar's own rows have the harness frame they came from,
  if any. When the row leaves the view and unmounts, its raw frame is discarded.
  On returning to the row, the reader can request the frame again.
- **Every text of a row is the harness's and is drawn as text, never as markup** (the
  manager's decision C): an agent's `message` and `delta` text is Markdown, drawn by the page's
  one renderer (`content/Markdown.tsx`, with the conversation's links, images and text rules)
  as written: no diagram drawn is its only difference (`asWritten`; raw HTML is shown as code
  everywhere); no chip; no image fetched (a link to its address, named by its alt text);
  links by the one rule of this page's renderings (`webLinks`: a message, an output, a
  Markdown file in the viewer): an `http:` or `https:` address with a host opens apart
  (`noopener`); any other (another scheme, `mailto:` and a bare e-mail address too, a path of
  this origin, a scheme-relative `//host`, the old page's paths, a footnote's link to the page
  itself) is drawn as its text. Every other text is plain and preformatted,
  a notice too, folded as any. In every text a row gives (a notice, a tool's
  title, a request's summary, a stop's reason, the launch's fields, a process's command line,
  which is drawn through the strict form, `visibleStrict`, with no emoji exception, and with
  the code point too of each space (Unicode's Zs) but the plain one and U+3000, which is seen as
  wide, of U+2800, the blank braille pattern, and of U+FFF9 to U+FFFC),
  a C0 control character (a terminal's escape) but tab and newline, and DEL, is drawn as its
  visible symbol (␛), and an invisible or reordering character (Default_Ignorable_Code_Point,
  which holds every Bidi_Control: a zero-width joiner between two letters too) as its code
  point (`⟨U+202E⟩`, as [security.md](../../security.md) shows them), but inside a
  well-formed emoji sequence (a heart's presentation selector, a family's joiners, the tags
  of the three recognised subdivision flags, England, Scotland and Wales; any other tag
  string is shown), which stays as written; in Markdown, on the text the
  parse decoded (`&#x202E;` too), by the one renderer, so a conversation's message is drawn
  so as well. A code of the harness's the
  dictionaries do not know (a tool's kind, how a turn ended) is drawn as the code.
- **Output that did not arrive** (the user, 2026-12-16). After this agent's
  last row, even with no rows yet, one quiet line says “Further output was
  not sent” and why. For `stopped: "source"` the machine could not read the
  output file. Otherwise the reason is the data service's refusal as given.
  The `output` notice updates the line. The reason clears when a page
  advances the affected start's position or a comparison finds its copy
  complete. Any earlier outstanding reason then appears (services.md 8.1).
  It adds nothing to Needs you. A temporary failure is retried in the
  background. A disconnected machine is already shown on its card.
  Neither adds a line.
- **What one row costs is bounded**: a text is drawn again only when it changed; a folded
  text shows at most 12 lines (a tool's output) and 2,000 characters; **a text or a diff over
  50,000 characters** (a notice's too) is shown folded as plain text with its size and "show all", whatever
  its kind. A diff names each file above its hunks, as text drawn by the page: a moved one by both its names (when they differ and neither is `/dev/null`).
- **As built (P5)**: the output is read by the page's one protocol (rule 4): the last rows
  when the view opens, `older` when the list nears its top, and on the output notice the
  reader catches up from the position held, page after page until no `newer`.
  All files form one history ordered by start number, then file sequence.
  A late page fills its place without displacing the row in view. A forward
  reply waits for any older read in flight to extend the loaded range.
  While older pages remain, rows above that range are left to those pages.
  An answer for a closed or replaced view is discarded. The row key (file, generation,
  sequence) distinguishes repeated numbers. Each block carries that key in
  `data-file`, `data-generation` and `data-seq`. Fold choices survive scrolling
  and paging, keyed by part and block. A joined block keeps its key (file,
  generation, turn, item and part) when an older page adds earlier deltas. The frame button
  uses the complete record's own sequence. Closing the list clears its choices.
  Its reads are their own module, beside the conversation's (the manager's decision 2).
  The list opens at its end and holds it. Whenever its rows or its view change size,
  or it scrolls, it follows only as far as the virtual list has measured. A row still
  to be measured stays in the window. When following moves the view, the virtual list is
  told its new place in the same step, not at the browser's later scroll event: the last
  rows once drawn stay drawn. A step that moves nothing tells nothing. One exception: while
  the browser delivers sizes to the page's own observer, nothing is told, since the list
  would change those sizes again within the delivery and the browser reports that as an
  error; its scroll event, or a height the list reports before it, tells the list. The list
  reports a height before the room for it is in the page: the view is moved the rest of the way
  as soon as it is, before the browser lays out, so rows added are painted with the view at
  them, never as empty room. Not reached: when rows already drawn get shorter all at once, a
  frame can show room below them until the list has measured them. The list lets go
  when the reader moves the view away with an upward wheel turn or key, a touch, or a
  pointer held on the list. Input that leaves the view in place does not count.
  When the reader returns to the end, the list holds it again.

### 5.4 The page of one thing to answer or to read

What the user can answer, and a message to them, has a page of its own in the middle (`next/answer/`):
a gate by its task; a question, an approval, a suggested change of the rules and a report by their message.
A row of "needs you", "answer it" on a card and a notification lead to it (7.2). **It is a second place and
not a second answer**: its blocks draw what the panel (5.1a), the card (8.3, 8.4) or the window of the rules
(section 4) draws, by the same modules, and what is written is kept once for the page, by task or by card.
So the pick, the note, the files and "Undo" are the same in both, and one window sends once.

| | Title, after what it is | Input | Output |
|---|---|---|---|
| A gate | Its title; what it is by its kind (5.1) | Who and when, its line; its text, **whole**; what was added; what it was given; "Add to what it asks" | The form, or what stands in its place (5.1a); beside the block's name how many tasks wait for it |
| A merge gate | The same | The facts from the records, then the teamlead's words apart, as in the panel; "Add to what it asks" | Yes or no, as in the panel |
| A question | The question | Who, with a worker's role, and when; its background | Its choices and its field (8.4) |
| An approval | Who asks for what; of a form, how many questions | What is asked, whole, as on its card | The harness's own options, or its form (8.3). One of a kind the page does not know: what came, raw, and the options that came with it |
| A change of the rules | For which of the three texts | The manager's reason, then the change against the text in force | Accept, Decline, and Edit, which opens the window of the rules on that text |
| A report | Its first sentence; of a system message its own words (8.1) | None: the message whole, in one block | None |

- **The frame** (`Page.tsx`) knows none of these: its blocks are handed to it. At most 1120 px wide. Over the title
  the way back: the intent by number and title, with the project before it when more than one is open; a gate's
  leads to its node and its panel, which has "Copy link" and "No longer needed"; a message's to its intent, or to its project. Before the
  title stands **what it is, in a word of the page's own**, since a title is an agent's words: a question with the title and the
  options of a merge must not look like one. The project is always in the title for a screen reader.
- **Input and Output stand side by side from a middle of 560 px**, as in the panel (5.1a), halves of one height. Narrower they stand one under the
  other, and the Output keeps to the foot of the window, half of it at the most, while the Input scrolls.
- **The right column is as it was**: a row leaves "needs you" in front, a card and a notification show the conversation,
  a gate's by its own thread, at the card.
- **What a page is of and where the conversation stands are two things** (3.3): `task` or `message` says the one, `thread` and
  `#m-…` the other. So "to the newest", a thread's way back and a link to a message of the same conversation leave the page
  and what is being written.
- **Project, intent and title come from what was read, never from the address**, and the address is put right by it
  with no new entry in the browser's history: a link in an agent's text cannot show one intent's question under another's name. What is
  not here, or may not be read, is "not here", and so is a task that is no gate.
- **The keyboard is on the title at every arrival**, the same row pressed again too, never in the form, also where a pick
  or words were kept: a page that was not read is not answered by a key. "Answer" and its keys are 5.1a's and 8.4's.
  It shows its ring there as the browser has it, after a key and not after the mouse; never when a notification led there.
- **"Add to what it asks" is the last thing in the Input of every gate that is not done**: the panel's own (W39), with its one draft. It opens in
  its place. When the gate is answered or ends while the page is open the button goes and its line stays empty; words begun
  stay, with why they cannot be sent.
- **Settled elsewhere while it is open**, a page says so in the place of the form, with what was being written under it
  (5.1a, 8.4), and its Output stays as high as it was: what is under it does not move, unless words that are kept need more room
  than the form had. **A change of the rules belongs to its proposal**: once that one is
  answered, or another took its place, there is its message, "no longer waits" and no button; what became of it is in the
  window of the rules.
- **On a dropped gate nothing is said of its branch and base as they are now**, here and in the panel: the line may have
  another since. The commit it was for stays.
- **After the answer, "Next to answer"** stands in the place of the button that answered, and has the keyboard where the answer was given
  from that block. It leads down the list of "needs you" as it was opened, then from the top; the order is kept over the columns (`app/order.ts`),
  so a list that is folded, not on the screen, or has the thing still behind "1 new" changes nothing. Passed over is what was
  answered here and is not read as answered yet, and **an approval whose answer is on its way from any window** (`answering`, 14.1);
  undone, refused or failed, it counts again. With only reports left it is "Next to read", in the quiet form; with nothing left there is none, and the page stays.
  In the list the row whose page is open has the picked mark, the next one an outline. A row that was answered and is not confirmed
  is quiet, with no check and no word.
- **No key answers two things**: "Answer", "Next" and "Undo" take one press, and nothing of one that is held down; the keys of "Answer" act
  inside its form only, and "Next" leads to a title.
- **"Undo" goes along**: while another page is open, the strip at the foot (11) has every answer that is still in its three
  seconds: its title, the answer, its own "Undo"; side by side, under 768 px one under the other. Each goes at its own time. Undone, the page that is
  open stays, and the form has all that was in it.
- **The Talk** (`Talk.tsx`) is the last block of every page: the newest message between the user and an agent in the thread of the
  page, "All 5" for the others in their place, and one line to write in, which opens downwards once it has the focus or a text, where the intent takes messages. Cards are not in it: each has its
  own page. The line says by name who gets it, **whoever asked**, and sends that agent's id; of a gate, or once the asker is closed, the teamlead's. It is the box of the
  conversation (7.1), by the same words, with **a draft of its own, kept by what the page is of**: two questions of one thread have two, and the right column's
  box a third. What is sent goes to the thread and answers nothing.
- **A report is read by the rule of every message** (7.1); the box it has to be inside is the page's. What was on the screen is one set for every view of a place, so the conversation beside it knows it too. The newest
  report opened here leaves older ones unread, and is itself unread until they are read too.

## 6. The middle: a project, and the machines

### 6.1 A project (the user, 2026-12-02: «提议 4： 行»; the to-dos of decision 129)

A switch at the top: **merges | to-dos | manager | schedules**. **It opens on the to-dos** (the
manager's addition, answered with the same «行»): a project picked shows its roadmap first,
and the switch keeps no other choice between visits. Nothing here lists the intents.
"Schedules" says how many suggestions wait for the user ("2 waiting"), and the room for it is kept while
none does. Where the switch and that room do not fit beside the project's name, both stand under it.

- **Merges** (R9): the project's merge requests across its repositories, read whole,
  **grouped by intent in the intents' rank, and within an intent as its team made them**.
  Within a group, its open requests (no result, not withdrawn) come first. Each request: repository, its line's branch, the candidate
  commit, the line's review tasks whose `reviewed_sha` is that commit ("no review of this
  commit" when none), apart from them the delivered `tests` that ran on it, when there are any (they
  are no review: with them alone it still says "no review of this commit"), the
  line's findings by state, what the implementation and each review were started with and
  ran, and its result: "merged <commit> (fast-forward / merge commit / other)", "failed:
  <note>", "withdrawn". The user has no merge action. The implementation and each review
  are named as tasks are (`i14#5`) and open the intent with that task; the list's answer
  carries the line's implementation tasks and each task's number, read by one named read
  over the set of the list's lines (the manager's answer for P7). Drawn whole as plain DOM,
  and so are the to-dos: measured on the `year` data before anything is added (the
  manager's answer for P7).
- **To-dos: the project's roadmap** (decision 129; the user: «原来的backlog没啥用。 合并成待办吧。
  左侧是已经开始了的（包含准备委派） 待办就是原来的roadmap»). What has not started, in order. No
  backlog beside it, no tags (decision 130), no kind (decision 131).
  - **The list** (R21): the project's `open` to-dos in rank order, whole. Each row:
    its place handle, its title, its size (`S` / `M` / `L`, the same quiet mark as on the
    left), its text folded to two lines with "more", and who added it ("你", or the
    manager's name) and when. The name is the agent's as the page's list of the project's
    agents has it; an agent not in that list is drawn by its id's first eight characters
    (the manager's answer for P7, where this file was silent).
  - **Add** (W18): "＋ 待办" at the list's head: title, a few sentences, size. A manager's
    notes of what is unfinished are rows of this same list (data.md `todo`), marked by
    who added them.
  - **Edit** (W18) in place: title, text, size. **Order** (W18): drag a row, or Alt+↑/↓ on
    it. **Archive** (W18, `todo archive`, decision 132: «不要叫丢弃 叫 archive»): "归档" in
    the row's "⋯". It asks nothing, because nothing is lost: the row leaves the list and
    is kept as `archived`.
  - **Put off** (decision 129; [task-panel.md](task-panel.md) 2.11), the last group, under the archived: the
    findings put off in the project, as the present version's backlog draws them: by intent, each with its box,
    level, text (a link to its review, unfolded there), its review's name and its own, "scheduled" when it was
    picked, its number in an outside tracker, how long ago it was put off, and the note. With any picked, a bar
    stays at the bottom: "Do together", off with the reason over it when they are of two intents, of one not under
    way, or scheduled already; and "Drop", which asks for the reason. What comes or goes while it is open moves no
    box: it waits behind "N new", or stays, can no longer be picked, and says so.
  - **Archived to-dos** (the user, 2026-12-02: «行», decision 135): under the list,
    folded, "已归档 (N)"; opened, the archived to-dos newest first, whole (title, size,
    text, who added it, when it was archived). Each has one action, **"恢复"** (W18,
    `todo restore`, by the user or the manager): it is open again, at the end of the
    to-dos' order, and leaves the archived list; no question. An archived to-do cannot be
    started from there: restore it first.
  - **Start** (W18a), a button on every row: one transaction that makes the intent a
    draft with the to-do's title, its text as the goal and its size, and sets the to-do
    `started`, and posts a record card in the project channel (decision 134, below). The
    row leaves the to-dos, and the draft appears in the left column, where `intent add`
    puts a new intent.
    - **The user started it**: the page then picks the new draft (the user, 2026-12-02:
      «18 行»): the middle shows its empty flow with "delegate it to a machine to start",
      the right its channel.
    - **The manager started it** (the user asked «让manager开始他的时候呢»): **the page does
      not move**. Whatever the user looks at stays; the row leaves the list and the draft
      appears on the left, in place.
    - **Either way, one record card** in the project channel, written in the same
      transaction (decision 134): "mgr 开始了待办《笔记分享链接》→ i16 笔记分享链接", or "你开始了…"
      for the user's own. It has no recipient: no delivery, no state line, never under
      "needs you". The intent's chip opens the draft.
    A refused start (the project not open, W8's state) shows the refusal's words in place.
  - Nothing turns an intent back into a to-do; a draft can also be made with no to-do
    before it ("＋" on the left's intent list, W8).
  - The manager's start is tested end to end with the dev daemon's manager (a fake harness
    that runs the start through the API with its own token), not by a unit test (the
    manager's answer for P7).
- **Manager**: the manager's line (section 5.3's table) and its output, as for an agent of
  an intent. After a failed launch it stays stopped with the reason until the user starts
  it (decision 76). The manager is its role's one row, made with the project (data.md 6.1),
  running or closed; a closed one has "start again" (W6) on its line. The project's read
  carries it (14.1), so the left column and the middle draw the same row (the manager's
  answer for P7).
- **Schedules** (R28, W42; `projects/Schedules.tsx`, `ScheduleForm.tsx`; what a schedule does:
  [runtime.md](runtime.md) 6.1), in the order made.
  - **Each row**: the instruction's first line with something in it; its rule ("Daily at 08:00
    (Asia/Tokyo)", "Every 3.5 hours"); **Next**, in the browser's time, "Due, waits for the last run"
    once that time has passed and a run has not ended, or "Paused"; **Last**, when it was sent with
    section 9's words for it, a link that opens the run in the channel. One that did not take effect,
    was not delivered any more or cannot be confirmed has the colour of what has stopped.
  - **Run now** sends the last run the row shows, so that two presses on it start one (W42). It stays
    off for five seconds after a press, also when another Last is read meanwhile, and while the last
    run has not ended or the schedule is paused. **Pause** and **Resume** have one place, as wide as
    the longer word. A press of these is section 10's: it does what the button said, with the last
    run the row named, when the press began. **Change** and **Delete** are behind the row's "⋯";
    Delete asks once.
  - **The form** stands in the row's place, or above the list for a new one: the instruction; daily at
    a time in a zone, the browser's for a new one, or every N hours, half hours from 0.5 to 24. Under
    the rule stands what it comes to: for a daily one its first run if it is saved now, which the
    service tells (R28), in the browser's time, asked again once it has passed; for an interval that it
    counts from the save, and how many regular runs 24 hours can have. The rule it has already keeps
    and shows Next; a paused schedule shows "Paused". Save sends what the user changed and no more: what
    another window changed meanwhile stays (W42). A field put back to what the schedule has is not
    changed. A refusal stands beside the field it is of.
    There is no Save before the first run that is owed is shown; one that could not be read says so in
    its place, with "try again". While the form is being saved it takes no change and no Cancel.
  - **What a write leaves running** is said by Pause (the button's tip), by Save and by Delete, once the
    schedule has run: that the work of earlier runs goes on, and, while the last run has not ended, that it is
    asked back and may still start.
  - **The notice** of the form says what the manager may do by an instruction alone. In the form and
    above the list stands a link to each of the two texts of the rules that a run is worked by, for
    running the work and for the manager, while that text is empty.
  - **What the manager suggests** (W44; `Suggestion.tsx`) stands above the list, in the order it is to be
    read: who wrote it, with a link to its message; the instruction whole, never folded, drawn by
    `visibleStrict` as a change of the rules is (section 4); its rule; for a daily one its first run if it
    is accepted now, for an interval that it counts from then, and how many regular runs 24 hours can
    have; Accept and Decline, and that each run gives these words as the user's own. There is no Accept
    before the first run is shown, as for Save; Decline does not wait for it. It has no Edit: a
    schedule is changed once it is accepted. One answered, here or elsewhere, keeps its place, its words
    and its lines as they were, without its actions, until the view is opened again. It says what became
    of it, or that this could not be read, with "try again"; an accepted one no longer says who wrote
    it, and what it is changed to later is its row's to show. One accepted here comes into the
    list. One that a card leads to is read by its id: it is shown though it no longer waits, and
    one that was accepted is its row in the list. One that the list does not have yet comes to its
    place, with its answer, when the list does.
  - **Nothing moves by itself**: a schedule made in another window, and a suggestion that comes, wait
    behind one "N new"; a schedule deleted there keeps its place and says so.
- A project with no intent: "no intents started yet: start one from the to-dos, or tell
  the manager what you want in the conversation". It shows while the project has no intent
  under way and none ended, whatever the to-dos hold (the manager's answer for P7): both
  counts are on the project's row of `GET /api/projects`.

### 6.2 The machines (the correction to decision 101)

Reached from "machines" at the bottom of the left column. The whole middle's width.

- **On top**: "+ machine" (W7: its name, and the name used there to ssh to the always-on
  machine). A name ssh would not take (machines.md 3.2) is said while it is typed and cannot be
  sent. The page alone holds it, for the command. Before adding, explain the trust in both
  directions. The account running workriver there has access to all the user's
  workriver data and the service here can run programs there. Show the name
  and the command that joins it after adding, and copy the command here and from the
  card menu ([services.md](services.md) section 10; the user, 2026-12-28: 「可以」, and the whole
  command, 2026-12-29). When the data service runs from the installer's package, the command
  brings that package over ssh and runs its `install.sh --ssh NAME --join JSON`; otherwise, as in
  development, it is `workriver init`. JSON is the machine id and the data service's socket path in
  single quotes, a quote in it written `\u0027`. In both places NAME is what that machine said last
  (machines.md 3.3), else the name just typed, else `always-on`, for the user to replace.
  This machine's own card copies the two values alone. Removing says that the machine can
  still sign in over ssh until its key is removed. The data service makes its own
  machine's row at first start.
- **One card per machine**: name, machine service version when known, and
  connection. Before the first connection show "not connected yet" and when
  added. Then show "connected" while bound, otherwise "cut off since"
  with time and duration in orange. If the cut time is missing, show
  "not connected" without a time or duration.
  A removed machine says it was removed instead. Show the most recent refused
  connection and command order error separately with their times and reasons
  (machines.md 3.3). Translate by code with parameters. Show an unknown reason
  as text with its code. Only the user gets these details and the socket path.
  **Another version** (the user, 2026-12-29): when the data service runs from the package and the
  machine service's version differs, the connection's line says both, and at its end "copy the
  upgrade command" gives the whole command: the package over ssh and `install.sh --data` with the
  machine's own data directory, where its settings are; on the data service's own machine,
  `install.sh` where it is, with the same. A machine that has not said its ssh name, or whose data
  directory `install.sh` would not take, gets the versions and no command.
  **A card's height does not depend on what is read** (the user, 2026-12-25). Its head is the name
  and one line, cut: the newest refusal in orange, else the connection's words; "+N" counts the
  rest, which the name's hint and the open card's first part say whole. A refusal that appears
  is said by a quiet live region with the machine's name. The open card is a region of one height
  (420 px, at most 60 % of the window) that scrolls inside. In it, from the top: what is said of
  the machine, whole, in three lines that scroll; the load, in a room of one height; the
  harnesses, one line each, long cells cut and whole on hover and focus; the processes; what the
  copies of the code take, and its git; the output files. "Try again" and "read again" have their
  places in the head rows. The cards and the harnesses are those of the opening: one added or
  removed elsewhere waits behind "list changed: redraw", and a removed harness has no "remove"
  any more; the user's own add or remove is drawn once it has succeeded and is read, a refusal is
  said where it was asked. An open card whose machine is removed elsewhere keeps the room of its
  load.
  One card is open, the others folded. Keep "add harness" (W33) and "remove"
  (W7, except on the always-on machine). **Remove** asks once, saying what happens (services.md 6.5): its agents are marked closed and
  pending starts fail; processes may keep running there; what was not sent and work not pushed
  stay there; no file is deleted. A removed machine's card stays. It shows no load, processes
  or files, since nothing is read from it, but the processes it was asked to end and never
  answered for, with that it cannot be confirmed whether they ended. Opened:
  - **its harnesses**, a table: executable and version; the last version that passed the
    behaviour test, "not tested", or the failure; quota as last seen; while an agent there,
    not closed, carries an expired sign-in, "sign-in expired since 14:02, N agents" (no
    control: the user authenticates on that machine, 7.2); the machines' read carries it in the user's answer only (R1's, as "needs you"), per
    harness, as 14.1 groups it (since the earliest, how many agents), one read over every
    machine, not the card reading "needs you" (the manager's answer for P7); quota as "quota ran out, last seen 14:02",
    nothing when it was never seen (proposed, the manager's answer for P7); "run the behaviour test" (W34, asked once: it uses real quota; not in N4: the button comes with N3, which carries the test out);
    **Add harness** opens a dialog with Claude Code and Codex unticked. It says that
    ticking a program runs it with `--version` on this machine. Each ticked program
    shows its editable path and the version or why it could not be read. After an edit
    the user checks the paths again. Confirm is available only with a version for each.
    A changed result is shown for confirmation again. Cancel records nothing. Adding
    leaves every other harness as it was (the manager, 2026-12-14).
    **Remove harness** (W33a) on an active machine asks once, naming the machine and
    program. It says that the program stays on disk, running agents continue, and it
    must be added again for future starts. A machine need not be connected. Its card
    and the choices on forms omit the removed harness. A saved choice stays visible
    until changed. An expired sign-in still shows while an agent carries it.
  - **load** (R20): read when the open card becomes visible and once every 15 s while it stays visible
    ([two-way]); CPU and memory over the hour the service keeps as two lines, swap and
    each filesystem's free space as text, no threshold and no colour of level (the manager's
    answer for P7);
  - **processes** (R19), read when the card opens, when its connection comes or goes and by "read
    again", never polled. While a reading runs or after it failed the rows stay and nothing can be
    picked or ended. A reading that comes by itself confirms each row by the process's identity
    (pid and start, never the pid alone): its pick holds again; one that is gone keeps its row,
    marked "gone", and is picked no more; new ones, one that is of another group now (its start was
    stopped), another order or another note wait behind
    "list changed (2): redraw". "Read again" draws the list anew. They are in
    two groups: agents' processes (by agent, by its name, which the read's answer carries)
    and leftovers (whose marker names an agent that is not there, a start its row has left,
    or a start stopped or closed); select one or all, "end" (W30, asked once with the list,
    under whose each process is), each process on one line, then each "ended", "still running" or
    "could not be checked: not signalled". The amber note and the lines of what could
    not be read go under the agent they concern, even with no process listed (the user,
    2026-12-21). Its instance directory, harness record or a marker of this data directory
    identifies the agent. The note and lines go under leftovers when the agent has stopped
    or closed (the manager, 2026-12-22), when there is no such agent on this machine or
    when the read cannot tell whose process it is (for example, reading its environment failed). The machine's sweeps that are not final show
    with their words (section 9, a receipt's). All of them, each process with its word (the manager's answer for
    P7). Under the list, always, the one plain sentence (decision 97,
    sidecar.md 6.3): "A process whose environment the system does not show is not listed
    here. Anything else an agent left running can be ended by hand or by restarting the
    machine.";
  - **for the lines' code** ([machines.md](machines.md) 5.7), read with the processes: on the
    always-on machine what the copies take in all, "not measured in time" or "could not be
    read"; on each machine its git's version, or in orange that there is none, or that it is too
    old and which version is needed. What is not known is not said;
  - **output files**: each agent's file on that machine (by its name), its size (with
    `-wal`), the total the service gives, a warning when that total is above 10 GiB
    (sidecar.md).
- **Load, processes and output files are read from that machine** ([services.md](services.md)
  6.4). A cut replaces the load with `machine.cut_off` and says it over the processes, whose rows stay; a machine that never
  connected answers `machine.not_connected`. A read that failed
  says `machine.read_failed`, or `machine.read_too_large` when the reply was too large to send. Only a successful read can show an empty list.
  A change of connection reads the open card again.

## 7. The right column

The conversation (decision 101), and "needs you" as a second choice on top (decision 128).

### 7.1 Conversation

The channel of what the left has picked: the project channel (its owner the manager) or
the intent's channel (its owner the teamlead). While the machines are in the middle, the
conversation stays the one that was open.

- **A thread replaces the channel** in this column, with "← i14 channel" at the top
  (decision 128): one conversation is visible at a time. Opening: "reply in thread" on a message, a
  task's node in the flow, a row of "needs you", an address. Going back from a picked task's
  thread leaves the task picked and its panel open.
- **Any message's thread is Slack's** (chat.md section 1), and most threads are not a
  task's. A user or agent starts a topic in the channel. Every reply goes in the
  thread, including the first (the user, 2026-12-10). For example, a teamlead @s
  the user in the intent channel and the user replies under that message. Such
  a thread has no head: the root message, then the replies, each with its
  state line, then the input box, whose recipient is the channel's owner by default
  (chat.md section 2). The mock's screen 10 draws one.
- **A task's thread** is the same mechanism: its root is the system message posted when
  the task was made (chat.md section 1), and only a task's thread has a head: the task's name
  and title in one line, whose facts are in its panel (5.1a), a gate's too. A task the
  caller cannot read, or one of another intent, has a head that says "not here" and nothing
  of it. The thread's own root says which task it is, however it was opened (the task, the channel,
  a row of "needs you", an address) and whatever the middle has picked; so its blind worker can be
  written to there. Then the
  replies: the worker's questions, the delivery card, the findings' cards and the gate's (one line each),
  the approvals' cards. The task panel shows the output link and any short note.
  Open the link to read a long note (5.1a, the user, 2026-12-28).
- **Messages between agents are folded by default** (the user, 2026-12-26: «agent → agent：一样
  默认收起来»; workriver's own to agents since 2026-12-24). Only the recipient and the author
  decide: a message to `agent:<id>`, `manager` or `teamlead` that the user did not write, be
  it an agent's, a card or workriver's. What the user writes, what is to the user and what has
  no recipient is always shown, but for one: of a delivery of several texts only the card to the
  teamlead is drawn, the others only where the address names one. In both positions the switch in the title names both routes,
  agent to agent and workriver to agent. It remembers one choice in
  this browser across project and intent channels and their threads.
  **A run of folded messages is one quiet line in its place**, "3 folded" ("3+ folded" at an end
  of what is read while more remains there); a press shows that run, there, and leaves the
  switch as it is; one that comes later is folded again. It has one height whatever it
  counts, it is not a message (it is not watched for reading and no address names it), and it
  belongs to the page of its last message (`chat/fold.ts`).
  A link shows the addressed message without changing the choice. The open thread's root
  stays; in a channel a folded root stays only when its thread has a reply that is shown
  (`replies_shown`, counted by the service by the same rule, chat.md 3.4). The root of a
  task's own thread is not drawn in it, its head saying the same, unless an address names it.
  This changes neither "needs you" nor what counts as read nor what is delivered.
- **In a channel a topic is a block** (`--talk-block` on `--talk-ground`), its replies line in
  it; so is a card the user answers: a request, a question, a gate, a suggested change of the
  rules, a schedule the manager suggests. What workriver says and a run of folded messages lie on
  the ground between them, without one. A thread is one topic and has no blocks.
- **A topic's first sentence is its heading**, bold, over who wrote it and when, in the channel
  and in its thread; a question's card has the first of its titles that shows something there, as its row in a list. It ends at `。？！`, or at `.?!` before a space or
  the end, with the quotes and brackets that close after it, in the first paragraph's own text: none in a link,
  code or emphasis ends it, and one that ends within 12 columns (a full-width character is two, a reference twelve)
  goes on to the next. Without an end the paragraph is the heading whole, up to 160 characters, and above that there is none.
  A heading or a wholly bold line at the start is it; a list, a table or code at the start: none. The source is never cut:
  the parser's tree is (`content/first.ts`), so a link in it works wherever in what was read its address stands.
- **Messages** are real rows: each message shown is in the DOM at its real size, with
  no virtual list and no `content-visibility` (the scroller's wrapper sets it on its items;
  it is turned off: with it a jump to an old message ended out of view in Chromium). They are
  read in pages of 50 (perf.md 3.1). Scrolling up reads the page before. A jump (from "needs
  you", an address) needs a read anchored at a message (section 14.1). A page is read at an
  end when the zone (below) reaches past it. A page is named by `pos`:
  back before the first `pos` the list has, on after the last ([services.md](services.md)
  4.3). Folding changes only which rows are drawn. Pages keep their positions even
  when entirely folded. The list reads past such pages until it has rows to fill the
  zone or reaches the end in that direction.
  **A read's answer is for the list shown when it was asked**: once that list is gone
  (read anew, ended by a failure, closed with its view) the answer changes nothing, a
  failure as much as a page, and clears nothing of the list shown. Everything a list holds
  is its own (its positions, its page up and its page on under way): a list read anew
  starts with none of it, and an answer is checked and used in one step; an ask made of a
  list drawn before the last page came reads nothing. A notice that comes while a list that
  does not reach the newest goes on is kept, and read once a page reaches the newest.
- **One distance decides what the list holds and what it reads**: the zone, the view and one
  view's height on each side of it. The list holds the pages of the rows in the zone and
  drops the others, in the commit after the one that drew them (before the next paint when
  rows came; after the scroll or the change of size that moved the zone otherwise), and reads a page at an end
  when the zone reaches past that end (`chat/window.ts`). It holds one page more below the
  zone, and a list that does not reach the newest asks for the page after its last early, once
  the zone meets that last page: going down, the page below is then mostly in before a page
  above is dropped (WebKit, where a drop above shortens the range below the view, clamps the
  view to its end instead of keeping its rows; the manager's decision of 2026-12-13, a page over
  the bound meanwhile). It is only asked for early: nothing waits for it, and a page above
  may be dropped before it has come. So a page read at an end lies partly in the zone when it
  comes, or is the page held below it, and is kept, and a page is dropped only when it lies
  wholly outside the zone and is not that page, where nothing reads it again: whatever a page's size (a message
  that came is a page of one row; 50 one-line rows can be shorter than the view), the list
  comes to rest and asks nothing more until the reader moves or a notice comes. Each page keeps the
  positions the service gave it, to read the page before it and the one after it (`newer`
  while more remained, else `upto`): a page dropped is read again on the way back from the
  position its neighbour gave, never one worked out, and a list whose page at the newest
  was dropped no longer reaches the newest. The scrollbar stands for the pages kept, not
  for the whole conversation. **A selection holds its pages** (decided by the user): the
  pages of its ends, and those between them and the zone, are kept until it is collapsed, so
  a selection is never taken out of the DOM; the reads never stop, so the rows held grow only
  while the reader holds a selection and moves away from it. The focus holds nothing: a
  focused control whose page is dropped loses the focus (what its row's reader opened is
  kept apart, below). What
  a row's reader opened or began is kept by message id outside the rows (`chat/opened.ts`),
  for as long as the conversation is shown, a jump to another of its messages included, so a
  row read again is drawn as it was left:
  "show all" and the text it read, a card's whole request shown. The same parts in "needs you" keep their own.
  **What is written in a card's form is the page's**, by the card, whatever conversation is
  shown: it is there after a change of thread and back. A reload loses it.
- **A notice of chat, deliveries or agents** reads the list as its reader does (catching up,
  or kept as above), and then **the rows it draws again by id**, in batches of up to
  200 (`GET /api/messages?ids=`). The read includes folded channel roots on the pages
  kept, since a first reply that is shown brings its root back. A delivery's word, a place in the line
  and a root's count of replies can change without a new row in the list. A held message is replaced whole by a later reading
  of it, whichever read it came by. **A row of a page kept beside the view that comes into it**
  and was not read since the last notice, or since the stream came back, has this read made once
  more, so its count, its unread mark and how its card stands are right with no other notice. When that read fails it is a failed read as any
  other (section 11), and no row asks for it again before one is read. A notice that comes while a read is in flight makes that
  read stale: the view reads once more when it returns (the reader's rule, 14.3).
- **The list's scrolling is shadcn's message scroller's** (`@shadcn/react`, its wrapper
  `ui/primitives/message-scroller.tsx`; the user's decision of 2026-12-13): it opens at the
  bottom, follows new messages while the reader is at the bottom, keeps the reader's row
  when a page comes above, and puts a message jumped to at the view's middle. Rows dropped
  above are kept in place by the browser's own scroll anchoring. The page writes the
  scroller's place in one case only (the user's decision of 2026-12-28): right after it
  dropped a page above, before the paint, where the row at the view's top is over 1 px off. WebKit moves the view where the list
  below it is shorter than what went, and now and then keeps no row at all. **The bar is an ordinary product's** (the
  user's): on opening the newest is in view; when a page comes above, the row read stays in
  view (a small shift or flicker is accepted); a jump ends with its message in view; a place
  that is off and cured by scrolling by hand is not a defect.
- **A draft has no conversation yet**: an intent's channel is usable once it is delegated
  (chat.md section 1). The page reads an intent's list once the intent read says it has a
  machine, with the list's placeholder (section 11) until that read answers; a draft's
  conversation says it starts once delegated, and reads nothing.
- **The list opens with names and Markdown formatting** so rows do not change height under
  a reader at the newest. Both load alongside the messages and share one two-second wait.
  The list's placeholder stays during the wait. Cached answers need no wait. A failure
  counts as an answer and offers a retry. If the agents' read fails, "could not read" and
  "try again" appear above the list. Until formatting loads, messages use plain text.
  Until the agents are read, an agent shows its id's first eight characters. Only a
  completed read can say "not here". The title never holds up the list. Its line has its
  height from the start, with the project's title once the page has read it anywhere.
- **A message**: the author's mark and name (an agent: name and role; the user: "you"; the
  system: no mark, a quieter line), its time, its recipient as a chip ("→ teamlead", "→
  you"), its text as Markdown with its references drawn as chips (a task: `i14#5` and its
  title; an agent: its mark and name; section 3.4), its attachments, its state line
  (section 9), "reply in thread" with the reply count.
  A thread with replies to the user not read yet says so beside the count ("3 replies ·
  unread"; the user, 2026-12-10), by the rule of the left column's numbers (chat.md 3.3), until
  they are read: moving a read position is a change of `chat`, so the rows drawn are read again
  and the mark goes, in this window and any other. Neither the latest reply's text is shown nor
  a control to show just that reply. For a link whose text is a different URL, leave the destination
  preview to the browser on hover (the user, 2026-12-13). workriver adds no warning
  or preview of its own.
- **Its state line** (the user, 2026-12-02: «行», to the manager's amendment). **On the
  user's own message** that has an agent or a role as its recipient: always, in full
  (section 9), with "take back" while it waits. **On a message an agent or the system sent
  to an agent**: only while its delivery has not ended (not delivered, in progress) or
  when it ended in a failure (did not take effect, cannot be confirmed, not delivered with
  a reason, that is `not_done`); **once it took effect it shows nothing**. In the quiet form
  (smaller, the second ink), never with "take back": only the sender may take back
  (W25). So an agent's or the system's message that waits or did not get through can be
  seen as such ([delivery.md](delivery.md) section 9: a message the system wrote only shows its state), and the channel is
  not filled with "took effect".
- **A long message** (over 4 KB): its beginning, at most 12 lines or 1,200 characters, and
  "show all" (perf.md 3.4). A delivery card links to the task panel (5.1a).
- **System messages** are cards (section 8). A notice of a record whose one place is
  elsewhere is one line with a link: "feat/offline-core asks to merge a91e3b4 → merges".
- **New messages** arrive at the bottom; at the bottom the list follows. **While the list
  does not reach the newest** (after a jump, or once the reader went up so far that its newest
  pages were dropped), a control "to the newest" stands at its bottom: it reads the list anew
  from the newest and opens it at its bottom (after a jump, the address then names no
  message, so back returns to it). It is marked once a notice of messages came
  (a notice says nothing of where: it may be another conversation's), and from the start when the
  newest message went with its page before the view met it, as one does that comes while the reader
  is far up; one the reader saw before going up marks nothing. It carries no count, since nothing
  there knows how many. A message sent from
  such a list does the same, and its row is then drawn at the bottom. A page read on below a
  list that does not reach the newest is not new messages: the list does not follow it (following would draw its last rows and read on
  again, down to the newest, without the reader): the scroller follows only while the list
  reaches the newest. A reader's wheel, touch or scrolling key lets go of the message jumped
  to. The bottom is let go of by a wheel turned up, a key toward older messages or a touch;
  a wheel turned down or sideways there, or a key toward the newest, lets go of nothing: the
  next message still comes into view (the user, 2026-12-30). Back at the bottom of a list that
  reaches the newest, it follows again.
- **The input box** and the channel's Reopen bar (W13) stay together at the bottom of the
  column, including while the list loads, when it is empty and when the read fails.
  Either alone stays at the bottom too. A done intent's threads have neither.
  In a channel or a thread the box has the same thin border and padding as other
  fields. It grows and shrinks with the text and
  column width, from one line to eight including wraps, then scrolls. A conversation
  at the bottom stays there as the box grows. Without CSS `field-sizing: content`
  only explicit line breaks grow the box and wrapped lines scroll within it.
  Markdown; **Cmd+Enter sends**, or Ctrl+Enter, the key where there is no Cmd (either works
  on any keyboard); Enter and Shift+Enter are a new line (the user, 2026-12-31, of the
  Chinese input method: «在选择的时候按回车会直接发送。 现在发送按钮不是cmd+回车？», then «可以»). The empty box names the
  key as the keyboard does: "⌘↵" with a Cmd key, "Ctrl+Enter" without. A key of an input method
  does nothing here (section 13);
  "attach" (W32). **What it is for stands over the field**: in a channel its intent or project
  by number and title, then "New topic"; in a thread the task by number and title, or the topic's first sentence. In a thread the empty field and the button have the word, by who waits for whom:

  | | The field, and its button |
  |---|---|
  | Something in the thread waits for the user's answer | "Ask teamlead", "Ask" |
  | Something was said to the user | "Reply to teamlead", "Reply" |
  | Neither; a channel's has only "Send" | "Write to teamlead", "Write" |

  **The recipient is chosen in one place: the chip beside the button**
  (chat.md section 2: a name in the text is not an @). A click on the chip, or "@" typed
  as the box's first thing, opens the picker (the existing popover): the manager, the
  teamlead, the intent's workers, each with its state; one at most; with none the chip
  says who gets it ("to the manager" / "to the teamlead"). The first item names this
  default and is the only entry for the owner (the user, 2026-12-24). The manager
  remains a separate choice in an intent. A worker that cannot take it
  is greyed with why ("closed"; for a blind worker outside its thread "not visible to it:
  it sees only its review's thread"); the agents are read again each time the picker opens. **An agent named in the text**, by "@" and
  its name (3.4 (b): a bare name is ordinary text), is a reference only: drawn as its chip, sent as `<@agent:ID>` (3.4), it
  prompts nobody and does not change the recipient. A line stands under the box only then, or when a name was not
  found, and says who gets nothing. (The user, 2026-12-03, answering PROPOSED 22:
  «ok».) The draft is kept per
  place across a reload. **Files attached and not sent stay with the draft of their conversation** (the user, 2027-01-02), whatever is
  opened in between, until they are sent, taken off or the page is loaded again: nothing of them is written or uploaded before that, and
  while there are any the browser's leave warning asks first (section 11). **A file that was changed or deleted on the disk after it was attached** cannot be
  read any more: the post is held, refused by the name of that file, its words kept, and nothing of it was sent.
  **Sending hands the text over and the box is empty at once**.
  The hint for a name the page could not find goes with the text, so the list gets
  that space back in the same step (the user, 2026-12-21). Whenever the box is empty
  its name hints are gone, even if typing starts again at once (the manager, 2026-12-22).
  The message is drawn at once as "not delivered" (perf.md item 6), and its names are resolved
  before it is posted (the agents too, when the box has not read them: a list not read is
  not an empty one, and a post whose names cannot be read is not posted with them as typed,
  but held, and made again when sent again; a text with no "@" waits on no list); a second press finds only what was typed since, and nothing clears
  the box later. **What is sent and not written yet is the page's**, not the channel's shown:
  leaving a place loses none of it, and it is sent again when the stream is back. The list shows
  one written by its draft; an answer in a question's card (8.4) only by the message its own
  receipt names, since another window may have answered under the same draft, and one refused for
  how its question stands (`inputs.question_*`) is let go, since the card says it and has the words. Once one is
  posted, what made it (its text, its files) is let go: its row keeps only what it shows
  until the list draws it written. A post
  held while the service cannot be reached ("not sent yet") or refused (its refusal) offers
  the same two acts: send again, remove. An unsent post does not survive a reload; the
  browser's leave warning asks first (section 11).
- **A new message in a channel** opens its thread in the right column (the user,
  2026-12-13). The manager's reading: enter when the post's answer or the list first
  shows the user's own new message written. Do not enter on a failed send, after the
  user has left that conversation or started another draft, or for a reply in a thread.
  **The focus goes with the user** (the user, 2026-12-26): when the channel's box has it as
  the thread opens, the thread's box takes it in the same step, the caret after a draft that
  is there, so what is typed on goes into the thread. A focus put elsewhere stays there, and
  a thread the user opens by hand takes none.
- **Several messages in a row** (the user's input of 2026-12-02). Sending never waits for
  an earlier message: the box is free again at once, and the user can send the next. Each
  message shows at once at the bottom with its own state line. They are handled **one per
  turn, in the order written**, like a chat: all the user's messages are level 1 (order
  number 1000) and are written in the order sent, so the agent's sidecar keeps that order ([delivery.md](delivery.md) R4). The page posts
  all its messages, of every conversation and recipient, one at a time in the order sent, each once the one
  before is settled: answered, or shown written, whichever is first (not waiting on the agent's turn); one held or refused keeps its state, and the ones after it
  go on (the manager's decision, 2026-12-13; its cost: a post to another recipient waits behind an earlier slow
  one). While they wait
  each says its place and how long it has waited ("not delivered · 2nd in line · 1 min");
  the one being handled says "in progress"; then each takes its end. A message to another
  recipient has its own line at its agent and does not wait behind these there.
- **Take back** (W25), on the user's own message while it is `waiting`, and nowhere else
  (decision 111). After the click: "take-back asked" until the row ends (decision 173;
  while the agent's machine is cut off or the agent is not running, that is until it is
  back): "taken back", struck through; or "came too late", and then its own state.
- **What did not get through is told in the conversation** ([delivery.md](delivery.md)
  section 9): a thing the user sent that ends "did not take effect", "cannot be
  confirmed" or "not delivered" with a reason brings one system message that @s the user,
  posted by the data service, **where the user did it** (decision 127, one rule
  for every kind): a message, in its own place (its channel or thread); an answer, in the
  thread of the approval or question card it answers, beside the card; a stop or a close,
  in the channel where its agent is (its intent's; the project's for a manager), in no
  thread. It is drawn as a card (section 8.1) and is an unread message to the user
  until read (7.2). The failed thing keeps its state where it is; nothing is deleted.
  A stop that found the turn already over (`not_done`, `turn_ended`) leaves its
  delivery record alone. It sends no message to the user or the teamlead.
- **Adding to a message by clicking the place** (the user, 2026-12-02: «能不能做成默认没有chip，
  点击对应的地方追加», then «文件引用太复杂了 代码比如说选中之后可以直接贴到对话里这样？»). **The
  input box starts empty, and nothing is added from what is on screen.** The user adds by
  clicking the thing itself, **in the code view only**, where nothing else names lines.
  It goes to the box open in the right column at that moment, the thread's when a thread
  is open, the channel's when the channel is open (the user, 2026-12-13).

  | Where | "Add to message" puts into the box | After that |
  |---|---|---|
  | Lines picked in the code view (5.2) | Plain Markdown text: one line `src/sync/queue.ts L19-20`, then a fenced code block with the picked lines, language by the file's extension | **Ordinary text of the message**: the user can edit or delete it; nothing is stored beside the text, and it does not link back to the code |
  | A file in the code view | Its path, as text | The same |

  It is one mechanism, the message's text: there is no "context" field on a message and
  no reference form for a file or for lines. **A task is named by typing**, not by a
  button: "#" opens the completion (the tasks of the open intent, then the project's
  intents; a bare Enter or Tab picks, Shift+Enter is a new line, the send key sends), or the user types `i14#9`; either is drawn as the task's chip and sent as its
  full id (section 3.4). A node and a thread's head have no "add to message" (5.1). A
  finding gets no reference form either: it is a row in its review's panel, and to talk
  about it the user writes in that review's thread, or names the task.
- **An intent channel before delegation** has no input box: "the channel opens when the
  intent is delegated". An ended intent's channel is read only.

**What counts as read** (W24; the user, 2026-12-02). The read position is one `upto` per place (chat.md
3.3), and moving it marks every earlier message to the user there as read. So the page
moves `upto` only up to the last message to the user **below which every message to the
user in that place has been on screen** (the page knows them from the unread list of
section 14.1: one page, the oldest; marking them read is a chat notice, which reads the
next); an unseen one keeps the position behind it. A message has been on screen
when its whole row was inside the list's visible box, no pixel out (a row taller than the
box: its top edge, observed on its own) while the page's window was **in front** (the user,
2026-12-31): shown, and with the keyboard (`document.hasFocus()`; `lib/front.ts`). A page seen beside
the window the user works in marks nothing read; when its window gets the focus, the rows are observed
again and what is on screen then counts at once, with nothing to scroll or click (what was observed
before may have moved since). "Mark read" on a row of "needs
you" marks that place up to that message and says so: "marks this and every earlier
message to you in this place as read".

### 7.2 Needs you (where: decision 128)

**A list of links** (the user, 2026-12-26: «这个还和现行版一样 做成跳转到task节点的链接»).
"Needs you" says "do something". A system message says "know it". **Its label
carries no number** (the user, 2026-12-02). The numbers are on the left's rows
(section 4). The links below form **five groups, in this order**: blocking
(approvals, stopped workers, then gates, questions and changes of the rules together by their age), managers and teamleads, machines (cut off,
sign-in, quota, the service itself), decisions (reviews), messages. A group's head has its name
and the number waiting in it, and folds it. Hide empty groups. A project row names
its project.

**When the same event makes part of the data service fail three times in a row**, one
fixed line stands here (the user, 2026-12-13): “An internal part of workriver keeps
failing. See the log.” The service keeps running and neither skips the event nor
tries to repair it (runtime.md 12.7). This is a service notice, independent of any
project. A failure to send an agent's output belongs at the end of that output
alone, not here.

| Kind | A row | Read from | A click |
|---|---|---|---|
| A worker that stopped | "i14#5: worker-2 stopped 3h ago without delivering", the task's title. A worker that holds a task and is idle, once its teamlead was told (the second reminder), or whose process has been gone for a minute. Not one that waits on a request or a gate, or whose harness cannot be used, nor one on a machine cut off: those are other rows. One whose process ended while its quota was used up is here: it waits for no quota | The agents and the reminders sent (`views/halted.rs`) | The flow, the task's node picked, its panel |
| A teamlead not running | "i14: its teamlead is not running", why, the intent's title. An intent under way whose teamlead was closed, failed to start, lost its machine, or has been gone for a minute (until then it may be started again). **One that stopped soon after its start five times in a row** ([runtime.md](runtime.md) section 7) is a row at once: "i14: its teamlead stopped 5 times in a row and is not started again", and the last reason | The same read | The intent's agents (5.3) |
| A manager not started again | "Harbor: its manager stopped 5 times in a row and is not started again", the last reason. Only such a one, on a machine that is here; it leaves when the user starts it again | The same read | The project's manager (6.1): its line with the reason and "start again", and its output |
| A gate | A gate `waiting`: its name and title, its line, since when, a merge gate's commit by its first 8 digits; no answer on it | `task` (the waiting-gate index) | Its page (5.4); the right column stays on "needs you", for this row and each of the next three |
| An approval | An approval `pending` of any kind (command, file, permissions, question, denied): the agent, the task's name, since when; a denied card leaves by itself when the sidecar settles it at its limit ("not approved in time") | `approval` (the pending index) | Its page |
| A question | A question that waits for the user ([chat.md](chat.md) section 7, `may_wait`), read or not: "teamlead asks" (a worker by its name and "worker"), what it asks in two lines ("+2" beside it when it asks two more), the project and the intent, since when it was asked. It leaves at once when it is answered, settled by its asker or over, and is there again when it opens again | `question` by its index of the open ones | Its page |
| A change of the rules suggested | "Change the rules for everyone" (or for running the work, for the manager), the project, since when; no answer on it | `project_rules` by the suggestion, one a text | Its page |
| Findings to decide | A review of an intent under way with `open` findings that are the user's to decide: the user said so for the intent, or its teamlead does not run (as the row above has it, after its minute; also when the team finished and its teamlead is gone, which is no row above: nothing is left to start; **one recorded as closed is gone, whatever its team's state and wherever its machine is**). Its name and title, whether it was blind, how many are open of each level, how many come with a suggestion, since when; one row a review, however many findings | `finding` by the intents under way | The review's panel, the first of the highest level unfolded, where it is decided; the right column stays on "needs you" |
| A message to you | A message that @s the user, unread: first line, author, place; "mark read". **This includes the notice that something you sent did not get through** (7.1): it is a message to you like any other | Chat's unread list (section 14.1) | Its page, the list in front as above; of a merge without your yes (8.1) its place in the conversation, where the middle stays; of a suggested schedule the project's schedules, at that suggestion (6.1) |
| A machine cut off | A machine cut off for 2 minutes while work waits for it: its name, "cut off since 14:02" (the time it was last heard), "3 agents, including pending starts". The number is of agents: each not closed whose present start ran there, and each start still waiting for that machine (a team not yet formed, a start not yet taken); an agent whose own start waits is counted once. A manager that is closed, or that stopped on another machine and was moved (W2a), is counted on the machine it is on now, and only when a start of it waits there (X10, X12, `move_automatic`): one that merely may be moved, one closed by a removal and one whose request was taken up are not. Only the open projects and the intents under way are counted, as in the rows above. A machine with nothing waiting has no row, and one never connected has nothing. workriver cannot know why it is cut off and says nothing of it | The machines' connection and when each was last heard (section 14.1) | The machine's card (6.2) |
| A sign-in expired | One row per machine and harness while some agent there, not closed, carries `unusable_reason` `sign_in` (for Claude this includes a missing login before model output): the machine, the harness, since when (the earliest), how many agents carry it. **No control**: the user authenticates on that machine. The row leaves when no agent there carries the fact; each agent's is ended by its own sidecar ([runtime.md](runtime.md) section 6) | Agents not closed with `unusable_reason` `sign_in`, by machine and harness (section 14.1) | The machine's card (6.2) |
| A quota used up | "codex's quota is used up on studio", one row per machine and harness while an agent there, not closed, carries `unusable_reason` `quota` **and a message waits for it**: since when (the earliest of those agents), "3 agents waiting", "goes on by itself once the quota is back". An agent's own sidecar ends the fact, and it asks its harness or tries only while a message waits ([delivery.md](delivery.md) section 5), so an agent with none carries the fact after the quota is back, and is not counted; the message it is being tried with waits too, so the row does not come and go each minute. **One whose process ended (`stopped`) is not counted**, whatever waits for it: it has no sidecar to ask, and nothing goes on by itself; it is the row of a worker that stopped, or of a teamlead not running. Started again, it is counted once its new start says so. **No control**, and the words name nothing for the user to do. The harness is whichever said so | Agents not closed or stopped with `unusable_reason` `quota`, by machine and harness, and which of them have a message not ended (section 14.1) | The machine's card (6.2) |
| The service keeps failing inside | "An internal part of workriver keeps failing. See the log.", since when (the first of those failures), and where the log is: the service writes it to its standard error, so in the terminal of `workriver serve`, or, where the installer set it up on Linux, by `journalctl --user -u workriver-data`. One line whatever fails and however much of it; it says nothing of the event. It leaves when that event is handled, or has not come again for 60 seconds. What a machine service or a sidecar fails at in its own process is not in it | The consumer's memory ([runtime.md](runtime.md) 12.7; `agents/failing.rs`) | The card of the machine the data service runs on (6.2): the log is there |

- **A row, and a notification, of what can be answered or read opens its page** (`goToNeed`,
  `attention/shared.ts`; `goToAnswer`, `app/route.ts`, is the one way to a page): the address is of the
  page and, beside it, of its card's place in the conversation. Nothing is read before it opens: what a row does not know,
  the thread of its card, the page puts into the address once it is read.
- **A link to a request or a message of the project or the intent the middle shows changes the right
  alone** (the user, 2026-12-29): the view, the open panel or page and what is picked stay, from a link
  in the conversation and from one in an agent's output
  (`goToMessage`, `app/route.ts`, is the one way to a message's place). A link that knows the
  message's id alone reads its place first (`app/openMessage.ts`), and whether its thread is a
  task's own by that thread's first message; when that one cannot be read, the thread is opened
  without the task's panel. One of another place opens that place; a request asked in the
  thread of its task, that task's panel with it. The address holds both sides, so a reload and
  "back" keep them.
- **Opening a message is a move of the page, not a write**: it holds no control back, and the
  last click wins, from the same link too. One whose place is still being read ends when another
  is asked for, when the page moves (a click that leads somewhere, back, forward; also away and
  back to the same address) and when the view that holds its link is left without that (on a
  narrow page, another part); not when its row alone goes, its message delivered meanwhile. One
  that ended says nothing, also when its read fails.
- A waiting gate or pending approval tells the user through its own row and the
  numbers in section 4. Neither has a second row under messages, nor has a question or a
  change of the rules: the key of their rows is the message's, so a row, its sound and its
  notification come once, whichever part of the read has it.
- **Project rows cover only open projects** (decided by the user 2026-12-09): a gate of an
  intent under way in an open project, an approval of a manager of an open project or of an
  agent of such an intent, an unread message in an open project's places. What waits in an
  abandoned intent needs nobody. What
  waits in an archived project is in no row and no number; archiving is not refused for it.
- Rows sort by group, in a group by kind, then oldest first; reviews by their highest open level first; messages in one list over every place,
  by conversation, oldest first inside one (21.2 rule 4; decided by the user 2026-12-09). A row leaves when its source settles: the gate
  answered, the approval settled, the message read, the machine back, no agent of that
  machine and harness, not closed, carrying that fact (for a quota: not stopped, with a message waiting).
- **What the user sees of an expired sign-in** ([runtime.md](runtime.md) section 6;
  [delivery.md](delivery.md) section 8). An agent stopped in the middle of a task: the
  turn failed, and the message that started it is "not delivered" again unless the model
  had answered it. While a message waits for the agent its sidecar tries once a minute,
  so after the user signs in again the agent goes on with that message by itself. With
  nothing waiting it goes on when a message reaches it; it gets no idle reminder while
  the fact is on its row. The row stays while an agent there carries the fact, so also for one with nothing
  waiting, until a message reaches it and the model gives its first output for it. Claude sets this mark only before model output.
  Both measured versions took a replacement login in place against a fixture
  ([sidecar.md](sidecar.md) 5B.4).
- **A quota used up is told twice** (the user, 2026-12-13): by its row here, and by the
  notice to the responsible recipient ([chat.md](chat.md) section 7), which is written once
  when the fact is set, whether or not a message waits.
- Other problems only the user can resolve are shown where their objects are
  (section 3.2): a manager whose launch failed before it was up, on
  its project's line on the left and on its own line; an agent whose close cannot complete
  or that left processes, in orange on its line (5.3); leftover processes, on the
  machine's card (6.2), read only when asked (sidecar.md 6.3).
- Sound and a desktop notification on a new row: as today (section 18). The rows there
  when the page loaded are not new; a row is new by its key (a gate, a request, a message,
  a machine and harness), once per coming (a gate that waits again, a sign-in that expires
  or a quota used up again, comes again); one that only changes is not; rows seen while a switch is off are
  not new when it is turned on. The sound is shared by the open tabs (one plays). **A
  notification is for a user who is elsewhere** (the user, 2026-12-31): a row that comes while the
  page's window is in front (7.1) sounds and has none, then or once the user has left. Of two tabs
  open, the one behind notifies: its window is not in front. A notification is one per row, and its click goes where its row does ("needs you" when a
  card cannot be read), and brings into view what it leads to: the middle, or the conversation for what is there. A notification does not stay until clicked
  (an agent sets how many come: one a denied command) and is closed when its row leaves
  (the manager, 2026-12-10, from the review of P6). Its title and its body are each cut to
  one bound, 200 characters, the last "…" (an agent writes how long they are; the one
  place every notification goes through, `attention/notice.ts`).
- **As built (P6).** One read for the page (`needs`, then the unread pages to the end, 21.2
  rule 4), shared by the view, the sound and the notification, of the kinds `work`,
  `inputs`, `deliveries`, `chat`, `agents` (14.3; its one exception for a hidden tab is
  there). A row opens it where it is; one kind has an act beside it, a message's
  "mark read" (W24), which marks it and every earlier
  message to the user in its conversation read (read positions, chat.md 3.3). **A gate's row is a
  link** (the user, 2026-12-26). **A request
  has no action on its row** (the user, 2026-12-13, «a», asked again because no answer of
  the user's was found for the manager's rule of 2026-12-10 from the review of P6): a row shows
  its summary on one line, without the folder it runs in, its reason, an amendment or a
  file's change, and an answer there would be given to what was not shown (17 P4); it is
  answered on its page, which its head opens, and on its card. A message's author and place are named by the answer's `names` (R14: the
  agents who wrote the messages and the intents that hold them), a project's place by its
  title, **which the list's own answer carries** (`project_titles`: the open projects, of the
  same read that says which messages are unread), so a row's head is drawn once, with its
  name: the list does not wait for the project list and does not draw an id first. The titles
  are those of the opening; a project renamed while the list is open shows its new name at the
  next opening; a sign-in's or a quota's machine by the machines' read, made only while there is such a row. A
  plain list: bounded by what waits, it holds no place. **While open, the list changes only
  by the reader's act**, so no row's action comes under the pointer by itself: it holds the
  rows that were there when it was opened. A row that leaves stays in its place, settled, its
  action gone, as one line: what was done when the reader did it here ("marked read here";
  the manager, 2026-12-10, from the review of
  P6), "no longer waits" when it was settled elsewhere (the manager, 2026-12-11), a quota's then
  without its line of the agents waiting; a row
  that arrives is not put in: one line at the top says "N new" (its place is there from the
  opening, at zero too, so its coming and going moves no row below it; the manager,
  2026-12-11, from the check of P6), and a click on it, or opening
  the list again, opens the list anew from the read as it is (the user, 2026-12-11, from the
  code review of P6). The number on the bar changes at once. A group's head counts what
  waits among its rows drawn. A machine cut off is no exception: one that falls due while
  the list is open is behind "N new", and one that is back says "no longer waits" and stays
  until the list is opened again. Its row has no control: the machine by name, "cut off
  since" its last-heard time in orange, and its agents' count; its head opens the machine.

## 8. Cards

A card is a system message drawn by its record, in its place in the conversation (chat.md
7). A gate is answered in its panel and on its page (5.1a, 5.4), a request
on its card and on its page, where it is shown whole (7.2). Every conversation card already has "copy id" for its
record. Machine cards and agent rows also have it. The remaining "copy id" buttons are
due after the cutover (the user, 2026-12-13, «a»).

### 8.1 Records that are only shown

The fold of 7.1 applies to a card as to any message: by its recipient and its author. The
record kind has no part in it.

A card is drawn by its record's kind, which names the event the service posted (a task made,
assigned, delivered, a gate waiting, a gate answered, a finding, an addition to one, a line closed, a team
finished, an intent ended, a to-do started, a merge asked, a merge ended, a merge without the user's yes, an
agent's event, a request, a notice, a suggested change of the project's rules, a schedule's run, a suggested
schedule), one kind to one drawing,
whoever is its author. Where what happened is only in the service's sentence (an intent ended, a merge, an agent's event, a to-do started), that
sentence is the line, its ids drawn as chips. A record the reader may not read is its kind's
words and its id, "not here". A conversation reads its page again on a `work` notice too: a card
shows its task and finding as they are now. A notice to the user that something did not get
through is read when it is seen, as any message to the user (7.1); "mark read" is its row's in
"needs you" (7.2).

| Record | The card |
|---|---|
| A task assigned | "i14#12 assigned to worker-3": the one this notice told, whoever has the task now |
| A task made (a thread's root) | "i14#12 implement: <title>", "assigned to worker-3" or "not assigned", and "see it", which opens its panel, where the facts are (5.1a) |
| A task's delivery | "i14#12 delivered by worker-3 · see the result", which opens its panel; the thread it is pressed in, when it is the task's, stays as it is. One with checks says how many of them passed and failed, as the delivery counted them (data.md, `task.counted`), and so are its findings. A review's says the commit and its findings' count, by level, too |
| A finding | "P2-1 · accepted · see the finding", which opens it in its review's panel; its text and the decision's note are there |
| An addition to what a task asks; a task dropped | `i14#5 · something was added to what it asks`, `i14#5 · no longer needed`, each with "see it", which opens its panel, where the words are |
| An addition to a finding | "An addition to P2-1 · see the finding", in the same way |
| A line's handoff, the team's handoff | The handoff text, its beginning, "show all". It is to the manager, so folded; its text is in the flow too (5.1) |
| A merge request, its result | One line with a link to the project's merges (section 6.1) |
| A merge without your yes (`found_merged`, to you) | One line, in the page's language by its values, as text and not Markdown: first, in fixed words, that it went in without your yes, and into which base; then the commit (its first 8 digits), the line by its branch and the machine. The same words on its row of "needs you", with "mark read" |
| An agent stopped, closed, restarted, waiting for quota | One line, in the page's language by its kind and values ([chat.md](chat.md) section 2, `said`); one from before the kinds as it was written; a link to the agent. The same words on its row of "needs you" and of an agent's waiting list, there with the agent's name |
| A suggested change of the project's rules (`rules`, by the manager, addressed to nobody) | For which of the three texts, "Waits for your answer" while that text's open suggestion is this one, and the manager's reason, its message. While it waits "answer it" opens its page (5.4), after that "see it" opens the project's rules on that tab (section 4): the whole change is shown in both, and answered there alone, not on the card, in "needs you" or in a notification. While it waits it is a row of "needs you" (7.2). The user's answer is said in its thread, not on the card; one that ended without an answer has no word there ([chat.md](chat.md) 7) |
| A change of the rules, to the manager or a teamlead (`rules`, by workriver) | Its sentence (chat.md) |
| A schedule's run (`schedule`, by workriver, to the manager) | "Scheduled instruction you put in force", then the instruction as it was sent. The paragraph before it, which workriver writes to the manager ([runtime.md](runtime.md) 6.1), is left out, up to its first line "The instruction:"; a text without that line is drawn as it came. Of a long one (7.1) the beginning that came is cut with the paragraph in it, so it shows only some 300 characters of the instruction before "show all", which gives the whole. "Take-back asked", "came too late" and "taken back" stand in its head, with no button: a run is asked back by what is done to its schedule alone |
| A schedule the manager suggests (`schedule_suggestion`, to you) | That it suggests one, "waits for your answer" or what became of it, and the manager's reason, its message. A link opens the suggestion in the project's schedules (6.1), whatever became of it: it is shown whole and answered there alone. "Needs you" has it as any unread message to the user |
| The user's answer to it (`schedule_suggestion`, by workriver, to the manager) | Its sentence (chat.md) |
| A reminder | One line, to whom |
| An intent abandoned or superseded | One line, a link to the successor |
| A to-do started (decision 134), in the project channel | One line: who started it, the to-do's title, and the new intent's chip ("mgr 开始了待办《…》→ i16 …"), which opens the draft; no recipient, so no state line and not under "needs you" |
| A question its agent does not wait for (`question`) | Its form, or its answer (8.4) |
| Something you sent did not get through (`delivery_failed`, to you) | One line that @s you: what it was (a chip to it), how it ended in the words of section 9; "mark read". Unread, it is a row of "needs you" (7.2) |
| Something an agent sent did not get through (to that agent) | The same line, quiet: it is the agent's to act on |

### 8.2 A gate (W26)

One line in its thread: its name, what it is, its title, where it stands ("waiting for you"
or the answer in section 9's words), and while it waits the way to its page (5.4), else to its panel: what it asks, its answers and its form are
in both (5.1a). The message that tells the teamlead of an answer is one line too, with the same result.
These words also apply to the cards in lists. The note and files are
drawn with the answer. **What only the user can do** is called by the gate's kind (5.1); where no
kind is said (a notification), "manual step", 「要你动手」, 「手動ステップ」.

**A command only the
user can run comes as a gate** (decision 150), not as a kind of its own: the gate's text
has the command in a code block, with full paths; the block has "copy", as every code
block on the page has; the user runs it (in the client's terminal, or anywhere) and
answers in the words of that gate's kind (5.1a). A gate whose predecessor
was dropped never comes to wait (permissions.md X17): it has no card, and its panel says why.
One that waits already says so and is still answerable.

### 8.3 An approval (W27): command, file, permissions, a tool's use

- **Head**: "worker-3 asks to run a command" / "to change a file" / "for permissions" / "to
  use a tool" (Claude's), since when, "waiting for you" in violet. It names the agent and no
  task: a request records its agent, not a task (the manager, 2026-12-10); the card is in its
  intent's conversation. **A request of a kind the page has no words for** is headed by the
  harness's kind as text, shows the request whole as it came, and is answerable like any
  other, every option the harness states enabled with its own label, with no extra notice
  line (the user, 2026-12-13, «b»; the notice line the manager had added was withdrawn by
  the user the same day: «为什么要workriver认不认识这个处理»).
- **Body**: the summary (the command; the file and its diff, drawn, or as raw text
  when it cannot be drawn; the permissions asked), and **where it runs, where the harness
  says it**: the request's `cwd` (sidecar.md 4.3), a path beside the command, never guessed
  (not the agent's working directory): Codex's command, permissions request and denied
  command carry it; a file approval, a question and every Claude request carry none and
  show none. **The command and its cwd are drawn whole**: broken anywhere, never a box that
  scrolls sideways (a run with no space is no exception). **On approval cards only**, the
  command, its working directory and file paths (including each name above a diff) mark
  every character outside ASCII (the user, 2026-12-13, «a»). A visible run has a light
  background and its code points on hover. An invisible or direction-changing character
  is a red label such as `[U+200B]`, even in emoji. The manager's reading: a combining
  mark without a visible base in the highlighted run (for example, after an ASCII
  letter) has the same red label. Each run and label is isolated for direction so
  the text around it stays in order. One line explains the marks when
  present. Copy gives the original. The manager's reading: each copy button's
  accessible name says what it copies, naming the path or option when there are several.
  Nothing is blocked. The diff body stays as in 5.3.
  The manager reads the user's rule for commands and paths to include the permissions
  summary and each option's terms. Both show the same marks and count toward the
  card's one line, even when a command or path appears only in the terms.
  A tool's JSON input and the whole request use `visibleStrict`
  (no emoji exception). The reason when given; "show the whole
  request" (R11, as text, from the data service; "not arrived yet" until the output row
  that holds it has come, [services.md](services.md) 8.1). **A file's diff is never
  guessed**: R11 answers a file request with its item's `tool` row (by R13, the output's
  own rule); while no complete row of that item has arrived for this start, `item` is null and the card
  says the change is not recorded yet. Once the card has asked for R11, it reads again
  on an `output` notice while the request itself (any kind) or the file's change has yet
  to arrive. When both are there it stops. Other refusals show their error (section 11).
  No polling (14.3). The user chose to read the copy on 2026-12-16; the manager kept
  the file card's wait on notices and extended it to a missing request.
  Which of the item and the request a harness reports first is not measured.
- **Options**: exactly those the harness offered, in its order, with the page's words for
  workriver's ids (accept, accept for this session, decline, cancel, amend the exec policy,
  allow this host from now on, deny this host from now on, grant for this turn, grant for
  this session, deny; sidecar.md 5.5: an id says what its payload does); an
  `other:<n>` with the harness's own label. **No main button** (the user, 2026-12-13,
  «a»): all the options are drawn alike and Enter chooses none. Enable each action as soon as its conditions below are met.
  Add no delay when the card appears (the user, 2026-12-13). **An option the page does not understand** (an
  `other:<n>`, or an id not in the list above) **is enabled**: it is drawn with the
  harness's own label (or its id) and its terms as they came, and can be chosen, as when the
  harness is used directly (the user, 2026-12-13, «b», against the manager's rule of
  2026-12-11 that kept it off). Whether the page knows an option or a request's kind decides
  only how it is drawn; no enabling and no notice depends on it (the user's answers of
  2026-12-13: «b» twice, and «为什么要workriver认不认识这个处理»).
  **An option that accepts is enabled only when
  everything that decides what accepting does is on the card, whole; one that refuses or
  cancels (decline, cancel, deny) always is** (the manager, 2026-12-11, from the code review
  of P6). Whole is: the terms of each option whose effect is its own payload (an
  amendment, a grant's permission set and scope, one the page does not understand), drawn under the options
  by its option's words as it came (R11's `request` row: the wire's options carry no
  payload), such an option drawn only with them; a file's change drawn whole (not while it
  is read, failed, not recorded, without a diff, or folded past the drawing bound); a
  Claude tool's name and its whole input (what its allow sends; R11's frame), drawn open.
  A command's line and where it runs, a question and a denial are the card's own fields.
  While it is not whole, the card says that accepting waits for it.
- **An answer is a delivery** (order number 300; inputs.md 2.3). **Every answer written is
  listed**, oldest first, each with its state line. While an answer of the user's waits or
  is in progress the buttons are hidden, so a second is not sent by a double click. The
  answer's own POST answers with the request as it is now: the card draws that, and its
  buttons stay off until the record it was drawn from changes at the next read (a read from
  before the answer changes nothing; the manager, 2026-12-10, from the review of P6). One
  sent anyway is "not delivered: the request has ended" when the request
  ended with the first (delivery.md section 8). At `effect`: "answered: <the option>", and
  the card folds to two short lines: who asked what (the agent, the command cut to one line), and
  that. While an answer waits or is in progress the head no longer says "waiting for you": nothing
  is left for the user to do. **The card says what the user chose and that the harness
  then closed the request, and nothing of what came of it** (the user's decision of 2026-12-06 on answers;
  sidecar.md 5.5): what the harness did is in the agent's output, next to the card. An
  error reply to the answer: "did not take effect: the harness refused it", the general sentence of that
  reason (section 9). An answer that ended without
  effect while the request is still pending: the buttons come back.
- **Settled without the user** ("the harness withdrew the request", "the agent restarted
  and the request ended with it"): folded the same way. The card is open or closed by
  its request's own state, never by an answer's (inputs.md 2.3).

### 8.4 A model's question

**A question the agent does not wait for** (record `question`, chat.md 7; the user,
2026-12-13 and 2026-12-29; `--ask`, and what Codex asks without waiting). There is no request and
no approval (sidecar.md 5.5); the agent works on. Its first question
is the message's heading (7.1) and is not said again in the card; asked in a thread, it is in the form. Where a later
one is the heading, since the first title shows nothing, each keeps its own title in the form, in its order.
**Its background**, the text of `--ask` under the title, stands under the heading behind a line at its
left: it is the asker's words, not the page's. A card's `question` says how it stands (`state`) and for
which `opening` ([chat.md](chat.md) section 7); only the service decides that. While it waits it is a
row of "needs you" (7.2), read or not.

- **Open**: the form below, its choices always one of several, with "another answer". **A choice and words go
  together**, words alone are enough, and "None of these", apart from the choices by a line,
  only takes a pick back: alone it is no answer, and nothing is marked or asked for. Without choices it is not there.
  "Answer" or its keys (5.1a), once all are answered, send one message to that agent through the outbox (7.1): for
  each question its title as a quote, an empty line, the answer: the choice, the choice, an empty line and the
  words, or the words. The field is one and keeps its words when the pick changes; it says what they will be:
  "another answer"; with a choice picked "Add a note"; without choices "Answer". In an approval that is a form
  it always says "another answer", as words take a pick's place there. Each question's group has its title as its
  name for a screen reader, also where that is the heading, and its field has it too. It goes to the thread the
  card is in, a card in a channel to its own thread, with the card's id as its draft, from the second
  opening on with the opening behind it (`CARD:2`): an opening has one answer. Another word on an
  answer that stands is written in the box. **What is written never leaves the
  card** (7.1), not when it is sent either, so nothing has to come back into the form: an answer not
  sent is there to send again or, taken out, to change. While its answer is on its
  way the form is off, and "on its way" stands beside the button. Words that nobody sees (nothing is left of them once the service has taken
  out what hides) are no answer and leave a choice as it is, in a question the harness waits on too.
  An agent stopped, started again or on a machine cut off is answered as ever; the delivery waits.
- **Open again** (its answer was taken back or did not take effect): the same form, with the choice
  and the words that were given, or those written since.
- **Answered**: "answered · You · <when>", the message sent, but for the question its heading says, with its state line (section 9),
  and "see the choices", which opens what was asked. What is sent to a card's one question and is one of its choices, letter for
  letter, or begins with one and an empty line, has that choice drawn as the form drew it, but for a choice alone long enough to be cut, which is drawn as any long message;
  other words are Markdown, also those that go with a choice, and so is an answer to several questions. When the answer runs,
  [delivery.md](delivery.md) section 5 says: to what Codex asked in its present start, in the turn it is in; to
  `--ask`, as any message, once the agent is free.
- **Settled by its asker**: what was asked, to read, and "Settled by teamlead" (a worker by its name
  and role), without a form and without a word of an answer.
- **Over** (nobody waits for it any more: its agent closed, its intent ended, its project archived): what
  was asked, to read, and "No longer asked", for a closed agent with "the agent is closed".
- **What is written here and is not the answer that stands** (another window answered first, it was
  settled or is over) stays under the card, to copy or discard, unless it is being sent. Whether it is that answer
  is told by the message it would make, against the one that is stored; of a long one, of which
  the card has the beginning, by the message the receipt of what was sent here named, and only
  while nothing was changed since.
- **An answer not sent yet** says so on the card, with 7.1's two acts, whatever became
  of the card. One refused because the question is answered, settled, over or at another opening is not
  offered to send again: the card shows how it stands, its words with it. "Discard" takes the words out.
- **Its output came late**: the card stands where it came. When that is a minute or more after
  the agent asked, a line says "asked <when>".

**A question the harness waits on** (W27, kind `question`):

- A flat form (sidecar.md 5.5): each question its header, its text, its choices as radio
  buttons (check boxes when it is `multi`) and, when `other` is allowed, a field "another
  answer". "Answer" once all are answered. Each question's answer is the texts chosen, under
  its id; a typed answer stands for the choice of a one-choice question and comes last
  after a `multi` one's.
- **After sending**: the answers, and the state line, by sidecar.md 5.5's table of the answer (the card itself is open or closed by the request's own state, the second table there).
  At `effect`: "answered", with the answers given, as on any card (8.3): workriver saw
  Codex close the request and says nothing of what the model was given.
- **Every request card for a question says that the answer is stored.** A question the model marked secret
  reaches workriver unmarked on codex-cli 0.174.0 (sidecar.md 5.5; OPEN 23).
- **A question whose frame marks it secret** is refused by the adapter and has no card: a notice in the
  agent's place, "the agent asked for something workriver cannot show: a secret question";
  nothing in "needs you" (decision 91). An MCP server's form: the same, with its notice.

### 8.5 A denial by the automatic review: "approve one retry" (W27, kind `denied`)

- **Head**: "Codex's automatic review denied a command", the agent, since when.
- **Body**: the command, its cwd (the request's `cwd`, 8.3), the reviewer's rationale ("no reason given"). One
  sentence: "Approving lets the agent try once more. The original command stays declined;
  a retry is reviewed again and may be denied again."
- **One button**, "approve one retry". No count-down (the user, 2026-12-09): the page is
  not told when the request expires (14.1's `approvals/{id}`); the sidecar's timer decides.
- **While it is pending the button stays**, past the limit too when the agent's machine is
  not heard: a click is written as any answer and, after the limit, ends `not_done`,
  `request_ended` when the machine is back ("this offer had ended; nothing was sent").
- **After the click**: "in progress", then "answered: approve one retry", as on any card
  (8.3; inputs.md 2.3). The card's own text says beforehand that the agent sees the
  approval at its next step and that a retry is reviewed again. What came of the retry is not
  shown; a retry is a new command in the agent's output (decision 92's stated limit).
- **Expired unanswered**: "not approved in time: recorded as declined", folded; it leaves
  "needs you".
- **An error reply**: "did not take effect: the harness refused it", as on any card.
- It holds nothing: the agent's line does not say "waiting for you" for it.
- **A review that timed out** (90 s) is a notice in the agent's place, no card.

## 9. The state of what the user sent

Everything the user sends shows one of the words of [inputs.md](inputs.md) section
1.2, computed by the service (R24, P3) and drawn the same everywhere:
under the message, on the card, on the agent's line, in a machine's sweeps. A message, an
answer, a stop and a close are deliveries, whose six states ([delivery.md](delivery.md)
section 4) map onto the words; a gate answer and a sweep have a receipt.

| Words | Look | A delivery | A receipt | Beside the words |
|---|---|---|---|---|
| **not delivered** | Hollow dot, orange for an unavailable target and neutral otherwise (below) | `waiting` | — | What stands beside a row that is not ended ([delivery.md](delivery.md) section 9), the first that holds: what keeps the agent from running whatever its machine does ("the agent is closed", "stopped", "desk-mini was removed"; for a role never started, its start number 0 and no state word); "desk-mini cut off", in place of "its sidecar does not answer" and of "starting" while the machine is cut off; the agent's state when it is not running for another reason ("starting", "its sidecar does not answer", as its line has it in 5.3); that its harness cannot be used (5.3 rows 12, 12a); else its place and its wait: "2nd in line · 3 min". "Take back" on the user's own message, then "take-back asked" (7.1) |
| **not delivered**, ended | Neutral, a crossed dot | `not_done`, but `refused` and `no_output` | — | The reason (below). Nothing to do: it is over |
| **in progress** | Amber, a moving dot (still under "reduce motion"), and how long | `begun` | `accepted` (a sweep) | "in progress · 2 min", from the time `begun` was recorded; the agent's state or "desk-mini cut off" when it is not running or cut off, in the order of the row above; else that its harness cannot be used ("its harness cannot be used: quota, since 14:02", 5.3 rows 12, 12a), as beside a waiting row; on hover, when it was begun |
| **took effect** | Water | `effect` | `confirmed` | By kind (below) |
| **did not take effect** | Neutral | `not_done` with `refused` or `no_output` | `not_accepted` | The reason (below) |
| **cannot be confirmed** | Orange | `unknown` | — | "cannot be confirmed", the agent's present state, and a link to its output since |
| **taken back** | Struck through | `taken_back` | — | — |

**A waiting message in full** (the user, 2026-12-24). Its dot and words, and those
of a waiting answer on a card using the same full state line, are orange
when the agent is lost (its sidecar does not answer), stopped or closed, the role has
never started, or the harness is unusable for any reason, including quota and sign-in.
A removed machine (`Beside.machine_removed`) and one cut off (`Beside.machine_cut_off`)
are also orange. Starting, idle, working, blocked, a place in line and no fact beside the
word are neutral. A new fact must specify which colour it takes. Asking to take back
does not change this. The quiet form (7.1) stays in the second ink.

| Kind | Took effect |
|---|---|
| Message | "took effect" |
| Approval answer | "answered: <option>"; a `question`: "answered" and its answers. While it waits with its agent in reach, "on its way…". Nothing of what came of it (sidecar.md 5.5) |
| Stop (the user's) | "stop sent"; before any result, while its agent runs and can be reached, "stopping…" |
| Close (the user's) | "closed"; "closed; N processes are still running" when its outcome left some (5.3 row 5) |
| Gate answer | Manual test or design confirmation without options, "answered: OK" / "answered: Needs changes". Deploy, "answered: done" / "answered: problem". Merge, "answered: Yes" / "answered: No". With options, "answered: <option>", "answered: None of these" or "answered: problem" |
| Sweep | Per process: "ended" / "still running" / "could not be checked: not signalled" |

**The reasons**, in the dictionaries, by code. A delivery's ([delivery.md](delivery.md)
section 4):

| Code | Words |
|---|---|
| `turn_ended` | "not delivered: that turn has ended" |
| `request_ended` | "not delivered: the request has ended"; a `denied` card: "this offer had ended; nothing was sent" |
| `not_visible` | "not delivered: it sees only its review's thread" |
| `cannot_read` | "not delivered: the agent's machine cannot read this request" (a kind its sidecar does not know, or an answer its adapter cannot address to the harness's request) |
| `refused` | "did not take effect: the harness refused it" |
| `no_output` | "did not take effect: the turn ended with no output" |

A receipt's (inputs.md 1.2): `no_target` "it is not there"; `intent_abandoned` "the
intent is abandoned"; `already_answered` "answered by another
answer"; `not_waiting` "it no longer waits".

- **A thing the user sent that did not get through** (an end "did not take effect",
  "cannot be confirmed", or "not delivered" with a reason) also brings one notice that @s
  the user (7.1), except for a stop with `turn_ended`. "Taken back" does not: the user did that.
- **A teamlead's own stop or close of a worker** is a delivery too (`origin` `local`). It
  is not the user's: the page shows it on the worker's line as the teamlead's ("closing…:
  by its teamlead"), not as the user's input. The teamlead is told of a failure except
  when a stop found the turn already over (7.1).
- **While its harness cannot be used** (decided by the user 2026-12-09): the row shows the
  state last stated, `waiting` or `begun`, with "its harness cannot be used: <reason>,
  since <time>" beside it in both states. Nothing rewrites or hides a state for this case:
  each try the sidecar makes states the row `begun`, then `waiting` again
  ([delivery.md](delivery.md) section 10), and the words follow.
- **A delivery's failed tries are log only** (the user, 2026-12-09): the page shows no
  try, only the row's state.

## 10. Every user action

Every user row of [permissions.md](permissions.md) and every input of
[inputs.md](inputs.md). "States": the words of section 9 apply (an input: a delivery's
seven, a receipt's three), or the answer comes back at once and a refusal shows in place.

**What the user can press changes its place only when the user acts** (the user, 2026-12-25). So
a row has one height in every state; each act has its own place, empty while it is not offered
(`app/Placed.tsx`); a list keeps its rows and their order while it is open, one that left settled
in its place, one that came or changed its group behind a control the user presses
(`lib/kept.ts`); what comes late has its room from the start, and what goes leaves its room until
the user acts: above a control always, below it as far as the user has scrolled, or the browser
would move the rows to fill it. It holds for the agents (5.3), the machines (6.2), "needs you" (7.2)
and the connection's strip (11). The left column, the to-dos, the merges, the settings, the
recipients' menu, go to, the title line, the line key and an agent's waiting list follow it
later; the conversation, an agent's output and the flow each need a design of their own.
`e2e/still.spec.ts` holds it: a new place is a new row there.

**What a press does** (`lib/press.ts`), on an act of an agent's line and every other placed act:

- It records its target (the agent, its start and turn) when it begins: the primary button going
  down on the act, or Space or Enter. The act keeps its button while it is pressed or has the
  focus, also when it is no longer offered.
- Each pointer and each key has a press of its own, from its start to its click. Only the click
  that ends that press does the act, once, on that target. A click that names its pointer ends
  that pointer's press and no other. A release elsewhere, a cancel, a context menu, the window or
  the button losing the focus, a release that no click follows within a second: nothing is done;
  nor by a pointer's click that ends no press on record. A pointer's press goes on when the focus
  goes from the button to nothing or to what holds it, as WebKit moves it at a mouse press.
- A press that begins while the act is not offered (its button is there for the focus alone), or
  while its write is on its way, does nothing, whatever has changed by its release.
- There for the focus alone it looks unavailable, not on its way: struck through, its border
  dashed. Its hint says why ("Not available now: what it acts on has changed.") in place of the one
  it had, and opens by itself when the keyboard brought the focus. Tab and Shift+Tab leave it.
- An activation with no press before it (a screen reader, a voice command) says that it is no
  pointer's, whatever it counts, and takes what is shown then, if it is offered.
- The rules are our own code: why not React Aria's `usePress`, with the sizes, is at its head.
- Stop and close name the recorded start (a stop its turn), and that target is what protects: the
  service takes the user's order for an older start or turn too, and carries it out on that one
  only. So an order accepted is not yet an effect. A stop whose turn has ended is not delivered
  (the line says so); a close of an older start leaves the newer one untouched, and of one closed
  already it answers so. "Start again" names none: the page sends nothing when it knows of another
  start or the act is no longer offered, and says so on the line.
- A question that asks once (`ActDialog`) keeps the target it was opened on and shows it: a close
  its start's number. Ending processes and removing a harness are also checked against the latest
  reading, when the question opens and when it is confirmed: a process that reading does not
  confirm, by its identity, one of a list of the agent's start before (5.3), or a harness it has no
  more, and the question says so in its place and sends nothing. It never takes another target instead.

A menu "⋯" (a project's, an intent's, a to-do's, a machine's, a file's: `ui/ActionMenu`) keeps the items it
opened with until it closes, whatever is read meanwhile; its place follows its button. One thing
of an item is live: it is disabled while a write is on its way. An act no longer allowed is sent
all the same and refused in place.

| Row | Action | Where | Asks | States |
|---|---|---|---|---|
| W1 | Add a project | Left, level one, "＋" on the project list's head. The manager starts on the machine that serves the page (`this` in `GET /api/machines`). The form offers the manager the harnesses registered there and the teamlead those registered on any active machine. If none is registered here, the dialog names the machine and disables Add. When a later read no longer offers a pick, the form shows and sends the first harness registered here with the model cleared (the manager, 2026-12-23). | — | In place |
| W2 | Edit a project | Left, level two's head, "⋯" → settings. Both roles offer harnesses registered on any active machine so the user can prepare for a move. Settings keep showing the saved harness and model; only what was changed since they opened, or were last saved there, is sent, so what another window saved meanwhile stays. If the machine lacks the saved harness, the start fails and the agent's line shows why (the manager, 2026-12-23). **Whether a merge needs the user's yes** (README 5.6) is a switch under "General", saved by the press. It and the sentence under it show what is recorded: what the answer to the save says until a read that began after it comes, also when its question was closed meanwhile. So a refused press moves nothing. While one save is under way, on or off, the switch cannot be pressed, also after its question or the settings were closed and opened again | Turning that switch off: once, for a merge cannot be taken back. Else — | In place; of the switch turned off, in its question |
| W2a | Where the manager runs; only while the manager is closed or stopped | The same settings | once, before moving | In place |
| W2b | Save one of the project's three texts of rules | Left, level two's head, "⋯" → the project's rules (section 4) | — | In place; from an older version refused, with the way to the present text |
| W42 | Make, change, pause, resume, run now or delete a schedule | The project's schedules (6.1) | delete: once | In place, its row read again; a refusal in the row, in the form beside what it is of |
| W44 | Accept or decline a schedule the manager suggests | The project's schedules, under the whole instruction (6.1); never on a card | — | In place; refused once it was answered or another took its place |
| W2d | Accept or decline a suggested change of one | The same window, under the whole change; its page, beside it (5.4); never on a card | — | In place; refused once it was answered or another text took its place |
| W3 | Repositories: add, edit the source, remove | Project settings | remove: once | In place |
| W5 | Archive | Project settings | once | In place |
| W6 | Start the manager again | The manager's line (project middle, manager); its reference lines on the left, level one's project row and level two's head (3.2: the one action a reference may carry) | — | In place, then the line; refused for a removed machine (below) |
| W7 | Register (its name; the ssh name typed beside it stays in the page), remove a machine | Machines (middle) | remove: once | In place |
| W8 | New intent: title, goal, size, the teamlead's harness and model | Left, level two, "＋" on the intent list's head | — | In place |
| W9 | Edit title, goal, delegation note (`brief`), size, who decides its findings; a field is sent only when it was changed in the dialog and what would be sent is not what the intent has at that moment | The intent's row "⋯" | — | In place |
| W10 | The teamlead's harness and model | The intent's row "⋯", in a draft and once the teamlead has ended, a done intent too (below) | — | In place |
| W11 | Rank | Drag or Alt+↑/↓ on the left | — | In place |
| W12 | Delegate | The intent's row "⋯", draft only | once | In place |
| W13 | Start the team again | The intent's row (state line and "⋯"); the teamlead's line | — | In place; refused for a removed machine (below) |
| W13 | Reopen a finished team's intent | The intent's row (4) and the foot of its channel | once, with a machine picker | Refusal in the dialog. On success the same intent is under way again. |
| W14 | Abandon | The intent's row "⋯", draft or delegated | once | In place |
| W15 | Supersede | The intent's row "⋯", draft or delegated | once | In place |
| W16 | Split | The intent's row "⋯", delegated | — | In place |
| W17 | Mark done | The intent's row, "finished, with the manager" | — | In place; the refusal names the condition not met |
| W18 | To-dos: add, edit (only the fields changed since its form opened are sent), order, archive, restore | Project middle, to-dos; restore on an archived row | — (archive keeps the to-do, restore undoes it: no question) | In place |
| W18a | Start a to-do | Project middle, to-dos, "start" on its row | — | The user's start: the new draft picked on the left (the user, 2026-12-02); a manager's start does not move the page; a record card in the project channel either way (decision 134) |
| W22 | Post | The conversation's input box; never held by an earlier message (7.1) | — | **Section 9's words**, with its place while it waits |
| W24 | Mark read | As the page reads (7.1), and "mark read" in needs you | — | — |
| W25 | Take back | On the user's own message while it is `waiting` (decision 111); nothing else can be taken back | — | "take-back asked", then "taken back" or "came too late" |
| W26 | Answer a gate, or pick one of its options | Its panel (5.1a); its page (5.4); "Undo" also in the strip at the foot | "Needs changes", "Problem", "No", "None of these" and options that ask for it require a note. "Undo" for three seconds | **Section 9's words** (a receipt) |
| W36 | Decide a finding, or change its decision | The review's panel, in the unfolded finding | to revise: a note; "Undo" for three seconds | In place: "Not sent yet", "Sending", "Recorded"; a refusal over the form, the note kept |
| W38 | Drop a task: "No longer needed" | Its panel's foot, while it is not done and no merge gate that waits | why; "Undo" for three seconds | In place: "Not sent yet", "Sending", "Recorded"; a refusal over the reason kept |
| W39 | Add to what a task asks, or to a finding, with files | The task's panel's foot, and the foot of the Input on a gate's page (5.4), while it is not done; the unfolded finding, whatever was decided of it | — | In place: drawn with the others once read; a refusal, the text and files kept |
| W40 | Link a commit to a task, or let it go | The panel of a commit of no task: the choice of the task; the task's Output: "Unlink" beside a commit linked by hand (5.1b) | — | In place: drawn once the tasks are read again; a refusal under it |
| W41 | End a line, with why | The strip of a picked line (5.1): "End this line", a dialog that says its branch is not merged and the teamlead is told why | "End", with a reason | The line's entry says "dropped", the strip who, when and why; a line that ended meanwhile, or a team that stopped, is said in the dialog, the reason kept |
| W37 | Have findings that were put off done together, or drop them | The project's to-dos, their last group (6.1) | to drop: a reason | In place: the rows; "Sent to …'s teamlead as one message", or that they were scheduled already and nothing was sent |
| W27 | Answer an approval, a question the harness waits on, a denied card | Its card; its page (5.4); not its row in needs you (7.2) | — | **Section 9's words** |
| W28 | Stop a turn | The agent's line (middle, agents) | — | **Section 9's words** (a delivery) |
| W29 | Close an agent | The agent's line, in rows 7 to 15 | once | **Section 9's words** (a delivery) |
| W30 | End processes | A machine's leftovers (middle, machines); an agent's listed processes: rows 1 to 3, row 5, a previous run's leftovers (5.3: a process it can name has an end button) | once, with the list | **Section 9's words** (a receipt), per process |
| W32 | Attach | The input box | — | With its message |
| — | Add to message (page only, no write) | Code view: floating beside picked lines, with "copy"; a file row's menu. **Not on a task's node or a thread's head** (the user, 2026-12-02); a task is named by "#" or by typing `i14#9` | — | Into the input box as text |
| W33 | Add harness (the user's design of 2026-12-13, [runtime.md](runtime.md) section 9) | A machine's card, 6.2 | Once for the paths and versions shown, again if they changed | In place |
| W33a | Remove harness | A registered program on a machine's card, 6.2 | Once | In place |
| W34 | Behaviour test (not in N4: N3) | A harness on a machine's card | once | In place, then its result |

**Manager’s machine (W2a).** Show the current name and a separate Change machine
action. Explain when the manager must finish closing or stop first. List every
non-removed machine as in W12. Disable the current machine, a machine never
connected, one cut off (with the time), or one missing the manager's saved
programme, with the reason. Confirm with the words of [machines.md](machines.md)
Q7, say whether this manager will start automatically or the user starts it
afterwards, and warn that unpushed work stays behind and old messages may run
again on a return. Cancelling sends nothing.

**The teamlead's harness and model (W10).** Offered while the row's `acts` has `lead`; not shown
while the teamlead runs. An intent that has a machine is offered the harnesses of that machine;
one with none, or whose machine was removed, those of every active machine. Once the intent is
no draft, one sentence says what the next start keeps, the same whatever is picked and with
nothing read for it: the same harness goes on with its conversation if that is still there,
another begins a new one, the tasks and messages stay. The empty model then says "the model it
last used, or the harness's default".

**A harness and its model**, in every form that asks for them (W1, W2, W8, W10, W15, W16): picking
another harness empties the model, which was the one before's; picking the saved one again brings
its saved model back.

**Reopen (W13).** In the intent channel alone, never in a thread, use the intent
and team from the same read. When the team is `finished`, offer "Reopen" with
a line explaining how to add more tasks. For a `done` intent it replaces the
input box. For a `delegated` intent it sits above the still usable box. No other
state offers it, nor any intent of an archived project.

All three places open the same dialog. Say that more tasks go into the same
intent. List machines as for W12, with the original first, labelled and selected
even when offline. If removed, name it and require a choice before enabling
Reopen. Explain what happens to the conversation below the picker only when a
machine is selected. For the original, say in normal text that the teamlead
continues its conversation or starts a new one if it is gone or its harness was
changed (W10). For another
machine, warn that a new conversation starts without the earlier one. Unless
the original was removed, add W2a's warning about unpushed work and old messages
on a return. Send `reopen: {}` to start-again for the original machine and put
the new machine's id in `reopen.machine` for a move.

**Start again on a removed machine** (without reopening, [services.md](services.md) 6.5). A project whose
manager's machine is removed, or an intent delegated to a removed machine, still names it,
and W6 and W13 are refused for it. The button is not shown. Wherever it would be, on the agent's line, the manager's line where
it is referred to and the picked intent's row, the line says why and gives the way out:
for a manager, give it another machine in the project's settings (W2a, allowed while it is
closed or stopped), then start it again; for an intent, supersede it (W15) and
delegate the successor (W12). It also says that work not pushed stays on the removed
machine.

Everything only the user may do is done on the page: the command line carries nothing of
the user's ([services.md](services.md) 4.2). The page never offers what the inventory does
not give the user: the T-rows (a teamlead's
`task assign`, `agent start`, `agent resume`, `finding decide`, `merge request` …) are not
on the page. The user asks the teamlead in its channel.

## 11. Empty, loading, cut off, error

| Situation | What the page shows |
|---|---|
| No project | Middle: "Add your first project" and the form of W1. Right: one line "pick a project" |
| A project with no intent | Section 6.1 |
| An intent not delegated | Middle: its flow is empty, "delegate it to a machine to start" with the row's action; right: section 7.1 |
| An intent with no lines yet | Flow: "the teamlead has made no line yet". Code: "this intent has no line yet" |
| Loading a view | The view's frame at once (title line, switch, input box), a quiet placeholder where the list will be; never a spinner over the page. A list keeps what it shows while it reads again |
| Loading a page of history | A thin line at the top of the list; the anchor holds. The line comes **after the cutover** (the user, 2026-12-13, «a») |
| The page service cannot be reached | **The strip at the foot of the page** (the user, 2026-12-25), 32 px, always there, over all columns (narrow, under the row of places), one line, cut, whole on hover and focus: quietly "connected" while all is well, so that nothing moves when it has something to say. An answer that can be undone stands in it too (5.4); only a second one on a narrow page makes it higher. Here: "not connected, trying again", and the time the last update was received, said as that and never as the time of the loss (the user, 2026-12-25). A different build takes precedence, with "reload". **40 s without a byte on the change stream, its keepalive (21.2 rule 2) among them, is this too** (the user, 2026-12-30), whatever other requests get: the stream is ended and tried again, and a try waits no longer for its first byte. **What was asked through the page's one client (`api/client.ts`) and has no answer then ends as one that got none**: what an open view reads is owed (the row below); a post is held; anything else the user did says that the service does not answer and is never sent again by itself; what is read once, when it is opened (a file's preview, an output whole), offers its own "try again". What is asked after that ends in the same way at once, unsent, until a try has found a connection that works. A try first asks `GET /api/session` six times as the API is asked and six times as pages and modules are loaded (a browser keeps the two kinds of connections apart, about six of each), until one is answered: an idle connection that died in the silence would else be used again. It is an attempt: the browser chooses the connections, and a module already on its way is not ended. An answer of another build stops the page first ([wire.md](wire.md) 3). A stream that ends or fails by itself ends no other request, and what is asked meanwhile is sent. Until the stream returns, this takes precedence over the pause in [machines.md](machines.md) 7.3. What is shown stays; input boxes keep their drafts; sending is held "not sent yet" until back; then every open view reads again. **A post held or sending does not survive a reload, and nothing is stored for it; while there is one, or a file attached and not sent (7.1), the page asks for the browser's own leave warning (`beforeunload`), registered only then and removed when there is none** (the user, 2026-12-10, "for now"). The session is still good ([services.md](services.md) 4). In the client, the client's own bar at the window's bottom also says so; the client neither replaces the page nor loads it again ([client.md](client.md) 2) |
| One read gets no answer while the change stream stays connected | What is shown stays, with no hint; with nothing shown yet, "A failed read" below. **The read is owed and made again** after the stream's own pauses (0.25, 1, 2, then every 5 s) until it is answered; a refusal is an answer. A read of several requests ends when all of them have, and a refusal among them is its answer. A list being read anew keeps the one shown. One timer a view at most, set only by a read without an answer and ended by the next read, by the view closing and by the stream going away (its first event reads again). A read with neither an answer nor an end holds back its view's next one until the stream is silent too (the row above). In a hidden tab nothing is sent: a timer already set may run out once, the read stays owed and is made when the tab is shown. A page asked by scrolling is asked again by the next scroll |
| Data older than what machines have applied | On every connected view, name the machine and the missing start or delivery ([machines.md](machines.md) 7.3). In the same strip. End the same line with “Work assignments are paused, but you can still read everything.” In Chinese, «已暂停派活，仍可查看。» (2026-12-14, user: «加»). Recovery instructions belong in the skill. During the pause M6 waits and M7 still copies output. A command gap or a different mark blocks one machine’s commands without raising this banner. The refusal on its machine card comes in L4 |
| Not signed in, or the session ended | The sign-in form (C3): the account's name and password ([services.md](services.md) 4.2) |
| A machine cut off (L4) | On the machine's card, its intents' rows and beside each of its agents: "cut off since 14:02"; after 2 minutes with work waiting for it, a row of "needs you" (7.2); its inputs "not delivered: <machine> cut off"; its reads (6.2, a diff, a raw frame) "the machine is cut off" ([services.md](services.md) 6.3, 6.4) |
| A refusal of a write | In place, in the service's words from the dictionaries; the code kept for "copy details" |
| A failed read | With nothing shown yet, in its place: "could not read: <words>" and "try again"; never an empty list or a zero in its place. **What is shown already stays** (the user, 2026-12-29), with the forms open in it, what is written in them, their files and the focus. The strip at the foot says "could not read again; what is shown may be old: <words>", with "try again" in a place of its own, until it is read: by that press or by the next notice. A different build and a lost stream go before it, the pause after it. It says one of the failures; the press reads every view that failed again. **The strip takes nothing from who is writing**: a dialog's veil ends above it, a press on it does not close the dialog as one outside it would, and leaves the focus where it was. What is not here any more, or not the user's to read (404, 403), does not stay: "Not here" below. This is held once, for every view (`api/live.ts`, `api/useLive.ts`) and for the conversation (`chat/reads.ts`), where a page asked by scrolling is asked again by the next scroll, and once it is read its own failure goes. An agent's output, in which nothing is written, is still replaced by its failure. If a module fails to load, the affected part reports the failure in place and stays unavailable until the next attempt, keeping the draft or plain text visible. |
| Not here | "not here" (section 3.3) |

## 12. The page's text

- Button and menu item names have no trailing ellipsis. Keep it for work in progress and cut text.
- Every string through the dictionaries in `i18n/`: English, Chinese, Japanese, in step.
- **Words chosen by kind**: an option's text by its workriver id; a `denied` and a
  `question` card's sentences by the request's kind; a reason by its code.
- **Not translated**: the harness's own words (an `other:<n>` label, a `notice`, a
  rationale, a raw frame), commands, paths, ids, commits; in mono where they are code.
- **Another's text is drawn through `visible`** (5.3's rule) wherever it is drawn: names
  and titles (a project's, an intent's, a task's, a line's and its branch, a machine's, an
  agent's, a file's), in text, tooltips, `aria-label`s and `alt`s, and inside a translated
  sentence; held inside the shared components most places draw through (`Content`,
  `ChipName`, `Tip` given a string, `Who`, `ActDialog` and `Choice`, a card's `AgentName`, a
  refusal's words and copied details) and at each other place that draws one itself
  (`src/next/shown.test.tsx` reads the source for a `.name`, `.title`, `.branch` or `.subject` drawn without it).
  A file is saved under its name as shown. Ids, form values, addresses and what is sent back (a
  copy) stay as they are. Commands, folders and paths use its strict form (5.2, 5.3, 8.3). A field
  in which a path is edited holds the path itself, which is what is sent; where its strict form
  is another (a tab and a line end marked too), that stands under the field, alone.
- Times: relative under a day, then the date; the full time on hover.
- Layout holds in all three languages (DESIGN.md).

## 13. Keyboard, narrow width, accessibility

| Key | Does |
|---|---|
| ⌘K / Ctrl+K | Go to: projects, intents and tasks by name (`i14`, `i14#5`) and title; tasks **after the cutover** (the user, 2026-12-13, «a») |
| ⌘B / Ctrl+B | Fold the left column |
| ⌘\ / Ctrl+\ | Fold the right column |
| 1 / 2 / 3, and 4 for a project (outside a text field and a list: a digit on a list finds one of its choices) | The middle's choice: flow / code / agents (a project: merges / to-dos / manager / schedules) |
| G then M | The machines in the middle |
| G then C / G then N | The right column: conversation / needs you (decision 128). On the page of a thing to answer (5.4), C leads to the line of its Talk |
| Alt+↑ / Alt+↓ | On the left: the previous / next row; on a picked intent's row: move it |
| Esc on the left column | Back to the projects (level one) |
| Esc | Close a popover or a dialog; else, one thing a press: back from a thread, then the task's panel (the channel is back on the right, whatever was there), then the picked line (5.1). Held down it is one press. Not in a field |
| ⌘↵ / Ctrl+Enter in the input box | Send (7.1) |
| ⌘↵ / Ctrl+Enter inside a form with "Answer" | Answer (5.1a, 8.4) |
| Enter / Shift+Enter in the input box | New line; with the "#" list open, Enter picks |
| J / K in a list | Next / previous message or node; R opens its thread: **after the cutover** (the user, 2026-12-13, «a»). The next / previous file of the code shown alone (5.2) |

**A key that belongs to an input method does nothing in the page** (the user, 2026-12-31): the
Enter that confirms a word, the arrows that choose one, the Esc that gives it up (a dialog's form
stays open), Ctrl+K that makes it katakana. WebKit ends the composition before the key that
confirms it, so a handler that a field's keys reach asks both `isComposing` and `keyCode` 229
(`ofInputMethod`, `lib/keys.ts`; the shared dialog asks for its Esc). A form's own submit
by Enter needs no question: it goes by `keypress`, which such a key does not bring.
**A key pressed in a row's edit form is the form's**: the row takes none of it (Alt+↑/↓ in a
to-do's form orders nothing).

For this release (the user, 2026-12-26, reaffirmed 2026-12-28), preserve keyboard
operation and the basics below. Keep existing accessibility support. No additional
implementation or review is required for screen readers, ARIA, assistive technologies
or contrast conformance.

Focus is visible: an ink ring (section 4; on the dark left column, its own ink). Every action is a named button; a state line is text,
not only colour; the moving dot is still under "reduce motion". Closed, a window gives the focus
back to what had it when it opened, one opened from a menu to the menu's button
(`ui/primitives/dialog.tsx`, `ui/ActionMenu.tsx`); the window of the rules not when it closed to go
to a message. Not in WebKit for one opened with the mouse from any other button than a menu's item or
a card's link: a button pressed there gets no focus, so there is none to give back.
A card's buttons are reached by Tab in the harness's order.
A tooltip is only read: a press or the pointer over it goes to what lies under it, since one that
the focus opened stays as long as the focus does, over the controls beside its own.

**Narrow width** (the user, 2026-12-02)

| Width | Layout |
|---|---|
| ≥ 1280 px | Three columns |
| 960 to 1280 px | The left column folds to a strip (it opens over the middle); middle and right side by side |
| < 960 px | One column at a time, and a bar at the bottom with three places: "projects" (the left column with its two levels, machines included), "work" (the middle), "conversation" (the right column). The needs-you number is on "projects", over all projects (the user, 2026-12-02); "conversation" carries none, as the right column's label carries none. The conversation is shown first; "work" for an address of a page (5.4), and when a row, a card or a notification leads to one. A task's node opens its panel in "work", in place of the graph, and its thread in "conversation"; "open the card" in the panel goes there; a link in the right column to a task, an intent, an agent, the merges or a machine opens "work" |

## 14. What the page asks of the page service's API

The page talks to the page service alone; the page service turns each call into calls of
the data service and holds no record ([services.md](services.md) S7). This is the API's
requirement list, for the slices that build it and for N4. Every read is authorized as its
R-row, every write as its W-row. **A list with a natural bound is returned whole; only a
channel or a thread and an agent's output are read in pages** ([services.md](services.md)
4.3); a line's diff, which its machine answers, is paged by file (21.2 rule 4).
Where a call needs something the ports or the fixed interfaces do not have, it says
so: those are **requirements for the API slice to design and have reviewed** (section 19),
not designs of this file.

### 14.1 Reads

| Call | R-row | Returns | Bound | Served by |
|---|---|---|---|---|
| `GET /api/session` | — | The account name, user flag, machine and version | — | The page service's sign-in (21.2 rule 2) |
| `GET /api/projects` | R1, R15 | Level one: open projects with their manager's line, their count of intents under way and their needs-you count. **As built (P7)**: `manager_agent` (R12, as `agents/{id}` has it: the project's own `manager` is its model) and `ended` beside `under_way`; archived count; whether a harness's sign-in on a machine has expired (the footer's words, section 4: how many machines, `signed_out_machines`, `cut_off_machines`, either of the two `troubled_machines`, and `unconnected_machines`, never connected); `older`, the proof shown on every view while work is paused (machines.md 7.3), otherwise null | All open projects | `projects`; the needs-you count from the gates' and approvals' indexes (a manager's approval, which has no intent, for its project) and the unread index of `message` (chat.md 3.3), per project: **requirement**, a count by project (19, item 11) |
| `GET /api/projects/{id}/sidebar` | R1, R15 | Level two: one project's intents under way (draft, delegated) in rank order: name, title, size, machine and its connection, README 5.2's state, needs-you count; ended count; the other projects' needs-you count for "← 所有项目" | Whole | `intent(project_id, rank)`; unread from the unread index of `message` (chat.md 3.3) |
| `GET /api/projects/{id}/intents?state=ended` | R4 | Ended intents | Whole | `intent` |
| `GET /api/projects/{id}/intents?state=under_way` | R4 | Intents under way (draft, delegated) in rank order, without needs-you numbers: the agents' `intent list` ([agents-cli.md](agents-cli.md) 2.3); the page reads the sidebar | Whole | `intent` |
| `GET /api/projects/{id}` | R2, R2a | The project, its repositories. **As built (P7)**: and `manager`, its manager's line (R12: an R2 reader reads its project's agents) | — | `projects`, `agents` |
| `GET /api/projects/{id}/rules` | R2b | The three texts of rules, for everyone, for running the work, for the manager: each with its version in force, its text and since when, and the suggestion that waits, with its text, its agent and its message; and the most bytes a text takes | Whole | `projects` |
| `GET /api/projects/{id}/schedules` | R28 | The active and the paused schedules in the order made, each with its last run and what section 9 says of that; the suggestions that wait; the most bytes an instruction takes | Whole | `projects`, `chat`, `agents` |
| `GET /api/projects/{id}/schedules/{schedule}` | R28 | One suggestion by its id, whatever became of it: a schedule once it was accepted | Whole | `projects` |
| `GET /api/projects/{id}/schedules/first?at=&zone=` | R28 | When a daily rule would first run, were it put in force now | — | `projects` |
| `GET /api/projects/{id}/todos` | R21 | The `open` to-dos in rank order: title, text, size, `added_by`, when; the count of `archived` ones | Whole | `todo(project_id, rank)` where `open` |
| `GET /api/projects/{id}/todos?state=archived` | R21 (decision 135) | The `archived` to-dos, newest first, each with when it was archived | Whole | `todo(project_id, state, updated_at)` (data.md 6.1) |
| `GET /api/projects/{id}/put-off` | R21 | The findings put off in every intent of the project, `deferred` or `scheduled`: the findings (`items`), each with its review's name and its intent's id, by level, then the longest put off; each of those intents once (`intents`): number, title, whether it can be given work (`takes`) | Whole | `intent(project_id)`, `task(intent_id)`, `finding(task_id)` |
| `GET /api/projects/{id}/merges` | R9 | Section 6.1's merges, by intent rank then request id. **As built (P7)**: each with `intent_no`, `intent_title` (R4) and `repository_name` (R2a), each kind read once for the list | Whole | **Requirement**: a named read of `merges` in that one order (21.2) |
| `GET /api/intents/{id}` | R4, R5, R6 | The intent and team rows, the lines with their merge requests and results, the teamlead's line, earlier attempts, **the counts of its tasks by state** | Lines: all (120 at most in the year set) | **Requirement**: a count by state on the tasks' intent index (a named read of `work`) |
| `GET /api/intents/{id}/tasks` | R7 | Tasks for the flow: id, name (`i14#5`), line, kind, state, agent, blind, dependencies, title, optional `review_of`, `finding_sources` and `given_sources` (the reviewed task, the tasks that reported the findings it answers and the tasks that supplied its inputs or versions to revise, ids for the drawing only, absent for a blind caller) | Whole | `work` |
| `GET /api/names?project=&names=…` | R4, R7 | The intents and tasks the names typed in the box or in ⌘K (`i14`, `i14#5`, comma-separated, at most 100) name now in the project, with their ids, titles and kinds; the page sends ids (section 3.4) | All the names of one box, in one read | `intent` by (project, `no`) among intents with no successor; `task` by (intent, `no`): **requirement** if `work` has no such named read |
| `GET /api/tasks/{id}` | R7, R8 | A task's panel and its thread's head: the task's facts and text, its evidence, its additions with who and when, the finding that caused it whole; its findings, each with its name (`P2-1`), its fields, what was added to it (`notes`, in this read only) and **every task it led to** (`leads_to`, in this read only); **the names of the ids in its texts and of the agents who wrote them**, as `chat`'s; a gate's answers, each with when, its words (section 9, a receipt's) and, once accepted, its `files` and what became of the message that tells the teamlead (`said`; both in this read only). A blind worker's own task has no names, no cause and no `leads_to` | — | `work`; names: `views`; gate answers: **requirement**, `gate_answer` by task (a named read of `inputs`) |
| `GET /api/chat?place=&before=&limit=` | R14 | A page back from the newest or from a `pos` (chat.md 4 `read`); each message with author, recipient, a long text's beginning, attachments' rows, its record's fields, **its delivery's state as section 9's words, the reason, the agent it is delivered to, its place in the line and the time it has waited (cannot be confirmed: since it was begun), the take-back request**, **the names of the ids in the page's texts, in the texts its cards draw from their records (a gate's text), of the agents who wrote its messages and of the intents whose conversations hold them** (a list over several places, "needs you", has no conversation to name them by): one map, for every reference and every bare full id found in them, every agent author and every intent place, to its kind, its page name (`i14`, `i14#5`, an agent's name), title and attempt, or "not here" (section 3.4), and **the reply count of each root** and, for the user, whether its thread has unread replies (7.1; chat.md 4) | 50, clamped 1..200 | `read` exists; reply counts: **requirement** (19, item 1); the ids' names: **requirement** (19, item 8) |
| `GET /api/chat?place=&around=<message id>` | R14 | A page around a message, with the `pos` to go on older and newer; for the jump and `#m-…` | 50 | **Requirement** (19, item 1) |
| `GET /api/chat?place=&after=<pos>` | R14 | A page forward after a `pos`: catching up after a hidden tab, scrolling down after a jump | 50 | **Requirement** (19, item 1) |
| `GET /api/intents/{id}/outputs[?task=]` | R26 | The intent's outputs, or one task's: number, title, task; no text | Whole | `work`. The CLI's; the page takes a task's from its task |
| `GET /api/outputs/{id}` | R27 | One output whole: its text and files, a gate's answer in its parts | — | An output is never changed |
| `GET /api/messages/{id}` | R14 | One message whole (`full`) | — | Exists |
| `GET /api/messages?ids=` | R14 | Beginnings (`beginnings`) | 200 ids | Exists |
| `GET /api/unread?place=&after=` | R15 (which), R14 (each row) | The user's unread messages in a place, a project, or with neither every place of the open projects (decided by the user 2026-12-09: an archived project's are not listed) (rows, not counts), for "needs you" and for 7.1's read rule, in 21.2 rule 4's order | 50 | **Requirement** (19, item 1); chat has `unread` as counts only |
| `GET /api/needs` | R1, R3, R10, R12, R15 | Section 7.2's kinds, and the open projects' titles (`project_titles`, by project id: what `GET /api/projects` gives the same reader) | Gates, approvals and machine rows whole; messages as the line above | Gates, approvals: their indexes (a gate names the task whose node is selected and whose panel opens, not a destination in chat); the questions to the user that wait (`questions`, [chat.md](chat.md) section 7; each with its intent's title, the first of its own that shows something and how many more it asks) by theirs, and the changes of the rules suggested (`rules`, one a text at the most), each with its card's message; messages: the line above; a machine cut off (`cut_off`: `machine`, `name`, `since_ms`, `agents`, the longest cut first): computed at each read from when it was last heard, its agents not closed and the starts that wait for it, never stored; the page reads again when the 2 minutes' timer says so ([machines.md](machines.md) 7.1); approvals: the requests `pending` of the open projects' agents, a manager's or of an intent under way, each without its answers (its row draws none; its card reads them, R10), its agent, the task its agent is doing, and `answering`: whether an answer to it is on its way, its delivery `waiting` or `begun` (`inputs`); every row's parts read together by their distinct ids (the gates' lines, the agents' tasks doing), never one read per row (the manager, 2026-12-11, from the code review of P6); a sign-in expired: agents not closed with `unusable_reason` `sign_in`, grouped by machine and harness (`agents`); a quota used up (`quota`, the same fields): the same with `quota`, of the agents with a message not ended, which are found in one read (`delivery`); what the service keeps failing at (`failing`: `machine`, `since_ms`; absent when nothing does): from memory, no read; the notice `agents` tells when it comes or leaves, the timer of the 2 minutes when it goes by |
| `GET /api/inputs/{id}` | R24 | One input with its state: its delivery's, or its receipt's | — | `inputs`, `delivery` |
| `GET /api/approvals/{id}` | R10 | The approval (its `cwd` with it: where it runs, as the harness said it, null when it did not), its answers with their deliveries' states, options or form. **Not `expires`** (the user, 2026-12-09): the card does not show when a request expires, and the protocol is not changed for it; the sidecar's `pending_added` frame does not carry it (sidecar.md 3.3; only the output file's `request` row has it), so `inputs` has no column for it | — | `inputs`, `delivery` |
| `GET /api/approvals/{id}/request` | R11 | The whole request as text, or "not arrived yet" while the output row that holds it has not reached the data service ([services.md](services.md) 8.1). **As built (A4)**: the complete `request` row in the data service's copy for this agent, start and seq; none there is `inputs.request_not_here` (404). **A file request (P6)**: also `item`, the latest `tool` row of the item it names in that file and start, whole, by R13 (absent for a caller R13 refuses), null while the file holds none (8.3) | One | The data service's output file ([services.md](services.md) 6.4) |
| `GET /api/agents?project=&intent=&state=live\|closed` | R12, R24 widened (19, item 14) | Agent lines with section 5.3's situation and, while its machine is cut off, since when, a closed one too (`cut_off_ms`); **the user's stops and closes that have not ended, and the last that ended, each with its state**; what waits for it (5.3: the message it is held at and since when, the count waiting); the previous run's leftovers count from the recorded sweep outcome. **As built (A4; by name since W1b, wire.md 2 item 5)**: `situation` is `{"row": name}` by 5.3's table, the row's name (`close_unanswered` 1, `close_harness_runs` 2, `close_not_up` 3, `closing` 4, `closed_running` 5, `closed` 6, `starting` 7, `unanswered` 8, `harness_runs` 9, `lost` 10, `stopped` 11, `blocked` 13, `working` 14, `idle` 15), `closed_running` with `running` and `closed` with `by` (null for a start never made); rows 1 to 3, 8 and 9 come from what the agent's machine last observed (in memory, 45 s); `file_refusal` beside the situation when this start offered an older file (machines.md 7.3); `waits` and `leftovers` only where R24 and R19 allow, else absent; each of `orders` (the user's stops and closes, R24) with its state, its reason and section 9's `word`, the service's (P5); `background` (`{text, count}`), what an idle agent runs in the background, as its sidecar last said it (in memory; 5.3), only for the user, in row 15 and while its harness can be used | Whole, live and closed apart | `agents`; orders: the user's stops and closes by agent (a named read of `delivery`); what waits: `delivery`'s index of what is not ended (`delivery_open`, data.md 6.1) |
| `GET /api/agents/{id}/waiting` | R12, R24 widened (19, item 14) | The waiting list of 5.3, in the order of [delivery.md](delivery.md) R4: kind, sender, first line, wait, a link to the thing (no place: 5.3) | Whole | `delivery`'s index of what is not ended for an agent (data.md 6.1), sorted by order number and written number; the first lines by `beginnings` |
| `GET /api/agents/{id}` | R12 | One line, as above | — | As above |
| `GET /api/agents/{id}/output?before=\|after=&limit=&raw=`, `…?row=<seq>&file=<file>&generation=<start>` | R13 | Rule 4. Read the last rows with no position, then back from `older` or forward from `newer` or `upto`. Only `upto` is always present. Rows carry their file, generation and sequence. `large` carries the header and sizes alone and `unreadable` the row's place. On a `raw=1` page only, an unreadable start number is omitted. `row=` checks all three values against the original and refuses a row whose start cannot be verified. A missing original is `output.unavailable`. An old request with only the sequence needs a unique verifiable source (`output.specify_source` if ambiguous, `output.no_row` if no row). `raw=1` pages through the specified file, by default the file of the latest start with output. Only this single-file read can report `file_changed`. The same byte bound applies to a body with its frame, even for one row. Pages include `stopped` only while there is a reason (5.3) | 500 rows or 4 MiB | Ordinary pages and approvals read the data service's copy even when the machine is offline. Only `raw=1` and `row=` open the regular file on the owning machine ([services.md](services.md) 8.1) |
| `GET /api/agents/{id}/processes` | R19 | Its live processes, when its output view opens. **As built (A4)**: `items` (each entry whole, as a sweep takes it), `complete` (whether the read found no failure for this agent or of unknown ownership) and, for the user alone, `incomplete` (the failures for this agent, line by line) | One agent | The agent's machine, while it can be reached ([services.md](services.md) 6.4) |
| `GET /api/lines/{id}/diff?commit=` | R17 | The line's change against its base, or one commit's, in the data service's copy of its repository ([machines.md](machines.md) section 5), whatever machine the line is on: changed files and their diffs; the line's commits. **As built (A5a)**: `pair` (the first page's: the id of the two commits read, by which the page knows newer code, `lines/{id}/code`), `from` (where the branch meets its base: `base...head`, where **the base is the line's base or its upstream, whichever the branch forked from**, so the commits a stale local base lacks of its upstream are the base's, not the line's), `to` (the branch's tip), `commit` when asked (a full id, 40 or 64 lowercase hex digits), `commits` (`from..to`, first parent, newest first, the newest 200; `more_commits` says older ones are not listed; any of the line's commits can be asked for, however old: its range decides, read as a stream), `paths` (the reading's changed files, in its order, `{path, status}`, from the first as many as make 1,000 rows of the tree (a file and each folder it opens a row each: the tree is drawn whole, and 1,000 rows took 31 ms to build and lay out in Chromium, 100 ms in WebKit, 10 cores at load 158), and `more_paths`, how many after them are not listed, which the tree says ("N more files not listed"); the code view's tree is whole from the first page up to that bound, its texts come by pages, a file not listed in the tree still in the list of every file; the list is the one the window is cut from, no git call more), `reading` (the first page's: a position naming the reading's two commits, for a file read whole in it), **`commits`, `more_commits`, `paths`, `more_paths` and `reading` on the first page only: a page read on from a position (`after=`) gives its files alone** (P4), `files` as `{ items, next }`, **each file with git's own patch of it** (`patch`: its `diff --git` head, its extended heads (modes, index, `Binary files … differ`), its hunks, `\ No newline at end of file` as git writes it; one `git diff-tree -p` for the page's files (two when the page holds a file and files under its name), no renames found, no external diff or text conversion, each name a literal pathspec (`:(literal)`) and what the reading holds under it excluded by the folders and files right under it, a path under another asked one asked in the second call (a pathspec names a folder's files too, and git's exclusion wins over a name asked: a file deleted and a folder of its name added; 4,000 files of long names under one name, each excluded by its own name, made an argument list over the system's bound; `f/` is not used, it names a submodule `f` too), so git writes exactly the files asked, names never read back out of the patch) and `add`/`del` counted in its hunks (what is shown is what is counted; no line diff runs anywhere else; the page reads the patch with its own reader, `lib/patch.ts`: cut at line feeds alone, a CR a character of its line, each hunk exactly the lines its head counts, each by its first character, an empty one a blank context line, so nothing a file holds becomes the patch's structure; diff2html's `parse()` was turned down: it makes every CR a line break and deletes git's "No newline" words anywhere before it reads), or `omitted` (no patch, no counts) when a side is over the size limit of a text (512 KiB), its patch is not UTF-8 (a patch is shown as it is or not at all) or its path is not, or an entry's under it (it is shown with the bytes it cannot read replaced, and so never named to git again, nor left out by name); a commit's own change is against its first parent, a root commit's as git reads a root. A file moved is its old path deleted and its new one added. A type change (a file made a symlink or a submodule, or back: git's `T`) is git's two sections for its one entry, the old kind deleted and the new added (how many is known from the entry's two modes before git runs); the page draws both, each with git's line of its mode, and no lines between. A commit that is not of the line's range is not here (`diff.not_in_line`); one whose parents a shallow clone left behind is not listed (`more_commits` is then true) and is refused by itself (`diff.at_the_cut`): git would show every file as added; a `commit=` that is not a full id is `http.bad_commit`; before anything of it was copied, `diff.not_arrived`; a branch that never meets its base, `diff.no_base`; if Git rejects `--no-lazy-fetch`, every page, one commit and a file read whole give `diff.git_too_old` (422, `machine`, the always-on machine's name, `found` from `git --version`, `required` `2.45`; with no git there `diff.no_git`, `machine` and `required`; [machines.md](machines.md) section 4). Otherwise a copy that cannot be read, one whose two commits do not check included, is `diff.unreadable`, in the service's words (what was wrong goes to the log, with the repository). Git reads in the copy's place and nowhere above it, objects as they are (replacement refs off), and is given commit ids alone, never a branch's name. **`patches=no`** alone: the first page with no file read, and with each commit what it changed against its first parent (`changed`: `merge`, `files`, `add`, `del`, `paths`, a merge's empty; at most 2,000 paths over all of them, the newest commits' first, so a commit may name fewer than `files`) | Paged by file in one snapshot: at most 50 files a page whose texts, which git compares, are at most 4 MiB together (one file at least), each blob's size asked before git reads it, a side over 512 KiB not read at all; so a page's patch is at most about its texts' bytes and a byte a line. The files are listed first without texts. What is counted is what is returned. A position carries `from`, `to` and how many files were given, so going on reads the same list whatever is copied since | The data service's copy, and no other place |
| `GET /api/lines/{id}/whole?commit=&reading=&path=` | R17, as the diff | One changed file of a reading, shown whole or between its hunks (5.2's "show" and "whole file"): `from`, `to` (the reading's, from `reading`: a branch that moved since changes nothing), `commit` when asked, `file`: the file as a page's file is, with **git's patch of it in which every line is context** (`git diff-tree -p -U<n>` for the one path, n the larger side's size in bytes and one, never fewer than its lines: one hunk of the whole file, its changes marked as in its patch, counted the same), or `omitted` over the size limit of a text. A path that is not one of the reading's changed files is not read (`diff.not_changed`), the file found among the names that are git's bytes as they are (a name not UTF-8, shown with its bytes replaced, may read as another file's, and is never asked by: its file has no patch to show more of); no `reading` is `http.no_reading`, one of another reading or commit `position.invalid` | Three git calls (four with `commit=`: first whether the commit is of the line's range, `rev-list`), bounded before git runs: the reading's entries (to find the file among them, by its place), the sides' sizes, then the one file's patch; a side over 512 KiB is not read; the patch is at most about the file's bytes twice and a byte a line. Asked once per file, when the user first shows more of it | As the diff |
| `GET /api/lines/{id}/code` | R17, as the diff, and asked before the copy, the machine or git is looked at: who may not read is answered the same whatever there is | What there is of the line's code, facts alone: `copy` (`none`; `held` with `pair` and `current`, false when the line's branch or base was changed since; `unreadable`, with the `reason` when there is one), `failed` (why newer code could not be copied, by the last try on the connection the line's machine has now; none when it is not connected), `machine` (`id`, `name`, `link`: `connected`, `too_old` to send code, `cut_off` with `since_ms`, `never_connected`, `removed`; null for an intent on no machine). A reason is its `kind`, `machine` (the name of the one it is so on: the line's, or the always-on one, which has the copies), `found` and `required` of a git too old, `required` alone of no git, and `detail`, git's own words, for the user alone. Which of these the page says, and in what words, is [machines.md](machines.md) 5.6's | One line | The data service: its copy, its connections, `projects` |
| `GET /api/attachments/{id}` | R16 | (An agent's machine reads it too, for the agent's own copy: [machines.md](machines.md) section 6.) **As built (A5b)**: the bytes, with the row's `mime` as `Content-Type`, its size as `Content-Length`, `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox`; `Cache-Control: private, no-cache` and `ETag` the bytes' SHA-256, quoted (P2b: the browser's own cache keeps what the page read, no cache of the page's own, but never uses it without asking; a read whose `If-None-Match` names the tag is answered `304` with no body, **only after the reader's right was checked** as for the bytes, so a session that ended or a right that went gets no bytes and no `304`); no name (the page has the row from the message's page, and makes a download from the bytes and the row's name: it fetches with its credential, so it never opens the route as a link). The row's message is read through the caller's chat scope first (R14), and a message the caller may not read refuses as that read does; an id of no row is not here (`files.not_here`). **For P2b**: the route never runs a stored file with the page's session (no credential the browser sends by itself), so the page, which fetches the bytes with its token and holds them, keeps them from running: a `blob:` URL has the page's origin and none of the route's headers. A picture is shown only in `<img>` (an SVG there runs nothing), **and its URL is let go as soon as the image has loaded or failed** (the picture stays drawn): a URL of the stored type that lived on could be opened by the browser itself ("open image in a new tab") as a document of the page's origin, an SVG's script with the user's session. The rule for every blob, a `Content-Security-Policy` on the page itself, is the service's; the text kinds are shown as text the page renders itself; anything opened or downloaded is a blob of type `application/octet-stream` with `download`; never a document from a blob of the stored type | — | The data service ([services.md](services.md) 6.4, U22) |
| `GET /api/machines` | R3 | Each machine has its version, `connected` from one snapshot of the bindings as in the brief, `ever_connected`, `heard_at_ms` for registration or a cut when known (machines.md 7.1), and registered harnesses with their paths and last quota reports, while only the user gets `socket`, `package` (`dir` and `version` of the installer's package the data service runs from, when it does), `connection_refused`, `command_refused`, `ssh` (that machine's own name for the always-on one, machines.md 3.3), `data` (its data directory for the upgrade command, `null` when `install.sh` would not take it) and `sign_in` (expired sign-in counts and times per harness, read in one query for all machines here and only for the affected machine on a write) | Whole | `projects`, `agents` |
| `GET /api/machines/{id}/processes` | R19 | The machine's agents' processes and leftovers, its output files' sizes, and its sweeps that are not final with their words (section 9, a receipt's). **As built (A4)**: an entry of an agent the reader may not read under R19 is left out, a file's size under R13 likewise (`files`: agent and bytes, its journal counted; `total`), `sweeps` only for the user (R24); `complete` for the whole machine for the user. For a teamlead only failures of agents it may read under R19 (even stopped or closed) and failures whose owner cannot be known count (the manager, 2026-12-22). For the user alone, `incomplete_by_agent` (each affected agent's id to its lines) and `incomplete` (the lines under leftovers). **As built (P7)**: `names`, the name of each agent the answer lists, from the rows the read reads (a leftover's marker may name one that is not there). For the user alone, `git`: `found` with its `version`, `too_old` with that and the version `required`, or `missing`; absent when it is not known (an older machine, a git that did not answer); and of the always-on machine `copies`, what the copies of the code take ([machines.md](machines.md) 5.7): `measured` with `bytes`, `unfinished`, or `unreadable`. Neither can fail the read, and each adds 2 s to it at most | One machine | The machine, while it can be reached ([services.md](services.md) 6.4); sweeps: **requirement**, `sweep` by machine |
| `GET /api/machines/{id}/load` | R20 | Samples. **As built (A4)**: `step_seconds` (5), `samples` oldest first (`at` in ms, `cpu` in percent of the whole machine since the reading before, none on the first, `mem_used`, `mem_total`, `swap_used`, `swap_total`, in bytes, and `disks`: the home folder's filesystem, then `/`'s when it is another, each `path`, `free` and `total`), `error`: why the last reading failed, or null; a failed reading keeps no sample. The service reads its own machine in its own process, no child spawned (sysinfo for CPU, memory and swap, `statvfs` for the filesystems), and keeps the hour in memory, as its last 720 samples (a ring: no clock time decides what is kept, `at` is only shown, so a clock set back keeps nothing longer): no file, no alert, no threshold (the user, 2026-12-10) | The last hour | The machine, while it can be reached. A cut is `machine.cut_off` (422), a failed read `machine.read_failed` (503), here and for processes and original frames |

### 14.2 Writes

One `POST` per W-row of section 10, each taking the exact target the user saw: a stop the
agent, start number and turn; a close the agent and start number; a sweep the list as shown,
each entry whole ([inputs.md](inputs.md) 2.4); an approval answer the request and the
option id or the form's answer; a gate answer done, problem or the option's id, with its note; a post its place, at
most one recipient, and the page's draft id **[one-way]**; a take-back the input's id.
Each answers at once with the row written or the refusal with its code.

**A post with files (as built, A5b).** Without files a post is the JSON body it was. With
files it is `multipart/form-data`: a part `post` holding that same JSON, then one part per
file, its `filename` the file's name. A post has a text, files or not (chat's one rule;
the user, 2026-12-28: a post of files alone stays refused, since with no words an agent has to
guess what to look at).
**The user confirmed the limits on 2026-12-10**: 32 MiB for the whole post,
20 files and 255 bytes per file name. The route allows 60 s for the body.
This budget applies only to a request whose bearer token names
someone, checked at its head before any of the body is read (a token that names nobody is
refused there); every other request, a post without a token included, keeps 21.2 rule 2's.
A message's files are read whole with it in every page,
so they are bounded where they come in (`http.too_many_files`, `http.name_too_long`). Each message
in a page carries `attachments`, each `{id, name, mime, size}`, in the order posted.
**A gate's answer with files** (`POST /api/tasks/{id}/answer`) is the same, its JSON in a part
`answer`, with the post's budget and limits. **So are a delivery, evidence and a note with files**, in a
part `deliver`, `evidence` or `notes`: every file of evidence or of a note is its own; a delivery's JSON names each by
its place from 0, in the note's `files` or in one finding's, exactly once
(`http.files_named_once`); the limits are for the whole command, and the JSON of each of the
four, with files or without, is at most 1 MiB (`http.texts_too_large`). A task's own read gives them as
`delivery_files` and as `files` on a check, a finding and a note, absent when there are none.

### 14.3 Pushed and read

- **One change stream** (`GET /api/changes`, server-sent events; R22): a notice says what
  kind of record changed; the page then reads; the stream carries no content.
- **A notice carries only the kind of what changed** ([services.md](services.md) 4.3,
  U21). The kinds are the nine the stream sends: `work` (intents, teams, lines, tasks with
  their dependencies, evidence and notes, findings), `merges` (merge requests and their
  results), `agents` (agents, the harnesses found on each machine, reminders, and a look of the agent's
  machine that moves its line, 5.3 rows 1 to 3, 8 and 9, the silence bound's passing among
  them: the consumer asks a look at it), `chat`
  (messages, read positions), `deliveries` (every delivery row: messages, answers, stops,
  closes), `inputs` (approvals, gate answers, sweeps) and `projects` (projects,
  repositories, machines, to-dos), `output` (the data service committed a later output position)
  and `code` (code of a line was copied, or could not be: [machines.md](machines.md) 5.3). **A view names every kind of what
  it draws and reads again on a notice of one**: what only grows (a conversation, an output)
  after the last position it has, a conversation its rows drawn by id as well (7.1); a
  bounded list whole. **A view reads at most once per
  0.2 s, the first time at once, and never twice at once**; a notice during a read or within
  the 0.2 s makes one read when both are over, however many came. A hidden tab reads
  nothing; shown again it reads forward from its position until it reaches the end (21.2
  rule 4). **The one exception** (the manager, 2026-12-10): the one read of "needs you"
  (7.2) reads in a hidden tab too, while the sound or the notification is on, so either
  can tell of a new row while the user looks elsewhere; with both off it is hidden as any
  view. With nothing changing it reads nothing (the idle bound, 15). Two reads are made with no
  notice: one that got no answer (11), and a daily schedule's first run, asked again once it has
  passed while it is shown (6.1). Else a view that has its answers runs no timer. The page
  has one, for the stream's silence (11): each byte sets it anew.
- **Read when asked, never polled**: processes, the whole request, a diff (a line's commits without
  their patches are read on `code`, 5.1b), a long message, `raw`.
- **Read on a timer while visible**: load, every 15 s on an open machine card ([two-way]).
- **Counted on the page only**: the denied card's countdown, "in progress · 3 min", how long
  a message has waited (from the read's `created_at`, data.md 6.1), relative times. They
  decide nothing.

## 15. Performance (perf.md section 2, N4's items)

| Item | Tier (aim / blocking) | How it is met |
|---|---|---|
| 1 Click, typing, @ completion, expand | 100 / 200 ms | The input box is its own component; the @ picker filters the agents already loaded; expand reads only a long message's rest |
| 2 Switch to an intent (also the large one) | 200 / 500 ms | Two reads at once: the intent (with its lines and the counts by state) and the last page of its channel. Item 2's "task list" is **the intent's nodes in view** (the manager's reading, section 19, item 3). **At 500 ms the title line, the line key, the counts by state and the nodes in view are drawn and take a click, and the channel's last screen is usable.** The large intent's first layout is item 16's, measured from the data's arrival, with a placeholder until then: the one case where the nodes come later than 500 ms; measure both |
| 3 Open a channel (the long one) | 200 / 500 ms | The last 50 by the covering index, drawn as real rows. The spike met the blocking tier at 297 ms p95 and missed the aim: instrument the list's mount and bottom alignment first, as it recommends |
| 4 Open a task thread (the long one) | 200 / 500 ms | As item 3, plus the thread head's one read |
| 5 Open a task's detail | 200 / 500 ms | A task's detail is its panel (5.1a): one read beside item 4's |
| 6 Own message shown "not delivered" | 100 / 200 ms | Drawn from the draft at send, replaced by the written row by its draft id |
| 7 "Not delivered" → "in progress" and on, one machine | 100 / 300 ms | The chat notice (deliveries); the newest page of the open place |
| 9 Someone's message shown, one machine | 300 ms / 1 s | The same; the list appends without moving the reader |
| 11 Paging up 50 | 300 ms / 1 s | The page's rows put above in one commit, the view moved by what moved its row, before paint; rows drawn again only when their message changes, a message's Markdown only when its text does |
| 12 Scrolling 10 s | No dropped frame / ≥ 30 fps, no frame over 100 ms | Windowed lists everywhere (left column, output, waiting list, merges), the conversation bounded to the pages within a view's height of the view; the flow draws only the nodes in view (React Flow's `onlyRenderVisibleElements`); Markdown only for drawn rows; images sized before they load |
| 13 First open to usable | 2.5 / 5 s | The left column and the current view's reads first; Mermaid, jsdiff and the layout library loaded when first needed, the Markdown parser with the page (34 KB compressed): the box needs it to send (3.4 (b)), and waits for no module; no task on open over 50 ms |
| 14 Agent output, one machine | 500 ms / 2 s | The output notice, then a read after the last position (including late rows of earlier starts) |
| 15 Partial refresh | as 9 | The notice of its kind, then the open views of that kind read again (14.3); the script counts the requests each change makes |
| 16 Flow's first layout, large intent | 1 / 1.5 s | One DAG of 1,500 nodes laid out in a Web Worker (`@dagrejs/dagre`, top to bottom); a placeholder where the graph will be until then. To measure first in N4: dagre on 1,500 nodes in one graph, which the per-line columns of the second draft avoided |
| 20 (page half) | items 6, 7, 9 hold | Notices by kind; a view reads at most once per 0.2 s (14.3) |
| Many things changing at once | items 1, 2, 3, 12 hold | Each view reads at most once per 0.2 s; rows keyed so only changed rows draw |

Measured as perf.md section 5 says: Playwright scripts under `frontend/web/perf/`, marks
only with `?perf=1`; and once more with the page open on another computer than the page
service's (perf.md 5).

## 16. What is not in N4

- A machine joined through ssh, and the cases of [services.md](services.md) section 9 for
  real: steps 5 to 8 of its section 11.3. The page draws what the data service records of
  a machine ("cut off since", "not arrived yet") and the reads its machine answers (6.4)
  the same way on one computer and on several.
- Search of messages, reactions, editing, deleting, direct messages, presence, push to a
  phone, several devices, pins (chat.md 8). Find within an agent's output.
- The whole repository's tree in the code view.
- Running a command as the user, an agent's terminal, seating anything. **The desktop
  client is in N4** ([client.md](client.md), slices C1 to C3 of section 21), a window with
  a terminal of its own that is the user's plain shell and no part of the page. An iOS
  shell is not.
- Answering an MCP server's form (decision 91). A sandbox agent (README 9.2).

## 17. One-way choices in this file

| # | Choice | Why it is costly to change |
|---|---|---|
| P1 | Addresses name objects by id (3.3) | Links get shared and kept |
| P2 | The user is whoever holds a session of the page, got with the account's password (21.2 rule 2); no command line is the user | [services.md](services.md) 4.2 and its section 12's doors |
| P3 | The service computes the words of section 9, the reasons and a waiting delivery's place; the page never works them out from rows | One place for the rules |
| P4 | Every write names the exact target the user saw | inputs.md 2.4 |
| P5 | A post carries the page's draft id; one message per draft id | A retry after a lost answer must not post twice |
| P6 | The change stream carries no content: a notice says only the kind of what changed, the page reads it ([services.md](services.md) 4.3) | Scope stays in the reads |
| P7 | The page gets its data only through `/api`, on the origin that serves its files: nothing in the HTML, nothing from the process, no mock inside the page (decision 141) | The page's files, and later the layer that serves its data, are split out without changing the page; the client is only a window ([client.md](client.md)) |
| P8 | The page has no call into the desktop client and does not know it runs in one (decision 142) | A page is content agents write into; a path from it to the client's shell would be theirs |
| P9 | A response is authorized part by part: a base and named additions, an addition the caller may not read absent (21.2 rule 1) | A route that agents call too would otherwise give them what is the user's, or refuse them what is theirs |
| P10 | Only a conversation and an agent's output are read in pages (a line's diff, a machine's answer, is rule 4's one exception); a page's position names what it counts in, and its reader goes on to the end (21.2 rule 4) | A jump that misses its message, a tab that stops half way, a row of output lost |

The layout, words, colours and numbers are two-way.

## 18. Kept as today (the manager's decision, not asked)

The first draft asked these; both are two-way and recommend today's behaviour, so N4 does
it and the user can say otherwise:

- **Sound and desktop notification**: off by default; a switch in settings; on, a new row
  in "needs you" sounds while the page is open, and shows a notification when the page's window is
  not in front (7.2). Where the browser or
  the system does not allow notifications, the switch is off and the settings say so. That can
  change elsewhere at any time: it is read as the settings open, and with them open as the window
  gets the focus and once more half a second later (the desktop client has the system's answer
  only then). The switch is on when the user wants notifications and they are allowed; what the user
  wanted is kept through a refusal, so allowing them again brings it back. Never asked yet, it is
  off, with nothing said. So it is in the desktop client started again while the system refuses, as
  WebKit does not tell a page that has not asked: turned on, it is refused, and the settings say so.
- **The look**: the dark left column, the river colours, the system font, presentation.md.

## 19. Reading questions and requirements, for the manager

Not the user's to decide.

1. **Chat reads the page needs that chat.md 4 does not have.** All are additive and
   served by indexes by place and `pos`, with no new table: (a) `read` anchored at a
   message id, with the `pos` to go on older and newer; (b) a forward page after a `pos`;
   (c) a paged list of the user's unread messages in a place; (d) reply counts for a
   page's roots. To be added to chat.md 4 and reviewed before the API slice builds them.
2. **Bounded lists returned whole** (14.1; [services.md](services.md) 4.3): the reads of
   intents, to-dos, lines, tasks, findings, agents, merge requests and machines answer
   whole, in one read; code.md 4.6's pages are a conversation's and an output's only.
3. **perf.md item 2's "task list"** means the intent's nodes in view (the manager's
   reading, written in section 15). For the large intent's first layout, perf.md item 16
   (data arrives → laid out, 1.5 s, a placeholder until then) gives a later bound than item
   2's 500 ms; N4 measures both, and if the layout cannot meet item 2, perf.md item 2's
   words for the large intent are the manager's to revisit.
4. **Named reads to add when their tables are built**: the user's stops and closes by
   agent (`delivery`, `by` the user), the sweeps not final by machine (`sweep`);
   `gate_answer` by task; a count of tasks by state per intent; a line's commits for the code view.
5. **The reads a machine answers** ([services.md](services.md) 6.4): a line's diff, a
   row's `raw`, a machine's processes, leftovers, load and output files. Each is an order
   of [services.md](services.md) 6.2 and fails with "the machine is cut off" while it is;
   their permissions.md rows are O6 (and R13, R17, R19, R20).
6. **A waiting message's place** (7.1, 9): one read of the agent's rows not ended
   (`delivery_open`, data.md 6.1, by order number then written number) per agent a page
   names gives every waiting message's place at once (`delivery::line`), whatever the
   number waiting. A place is a message's alone (5.3).
7. **A waiting delivery has no hold reason**: what stands beside it is its place in the
   line, a message in progress before it, and the facts of its agent's row (its state when
   not running, its harness that cannot be used now; delivery.md 9), not a reason of the
   delivery.
8. **Names on the page service** (3.4, decision 133). No change to chat.md section 4, to
   data.md section 3 or to the command line: agents see and write full ids. The page's
   service needs: a scan of a page of message texts for references and bare full ids, and
   **batched named reads of tasks, intents and agents by a set of ids** (each with its
   page name, title and attempt, through the reader's scope that `access` builds,
   permissions.md rules 3 and 4), if `work` and `agents` have none;
   and a read of an intent by (project, `no`) and of a task by (intent, `no`) for typed
   names. Only for the conversation: an agent's output page has no map (PROPOSED 20
   answered: the output is the record).
9. **Where the notice for a failed answer, stop or close is posted**: settled by decision
   127 (7.1). delivery.md section 9 and README 3.4's row 127 are written on the delivery
   branch, not here.
10. A force-ended worker is started by nobody (sidecar.md 6.4, T17); README 8 has the
    sentence on leftover processes.
11. **A needs-you count per project** (section 4, level one and the back link): gates
    waiting and approvals pending by project, and the user's unread mentions by project.
    Gates and approvals carry `intent_id` (and an approval its agent):
    a gate and an intent's agent's approval are counted through the project's intents, so
    the count costs in proportion to its intents under way; **a manager's approval belongs
    to no intent (data.md `approval`, a manager's too) and is counted by its agent's
    project**. Measure with the large set.
12. **Archived to-dos** (6.1, decision 135): R21 reads the archived to-dos and their
    count, data.md 6.1 names the index, and W18 has `todo restore`.
13. **presentation.md changes with N4** (section 2): violet (`--you`) changes only in
    "picked": it marks where the user acts (what waits for you, the primary button, a
    link); the selection outline, the file selected in the tree, a switch's picked choice
    and the focus ring take the ink mark; orange (`--hold`)
    means "look at this: it cannot be confirmed, cannot complete or cannot be reached". Its
    colour table is rewritten when N4's page is built, with this file's rules moved into
    `docs/design/ui/`.
14. **The waiting list's read** (5.3; 14.1's `GET /api/agents` and
    `GET /api/agents/{id}/waiting`) is a new requirement on permissions.md: the user may
    read, for an agent they may read (R12), every delivery of it that has not ended: its
    kind, its sender, its first line, its place and its state, whoever
    sent it (the user, the system, the manager, a teamlead, a worker). R24 today gives only
    the user's own inputs and "held at an unconfirmed message, N behind it"; the manager
    proposes widening R24 to this. The row's exact text is for that change of
    permissions.md, not written here.

## 20. The user's answers to this file's proposals

Each PROPOSED n of this file was put to the user, one line each, and answered: 1 to 20 on
2026-12-02, 21 to 23 on 2026-12-03. The mock draws 1 to 20.

1. （用户 2026-12-02 已答：«替换»，决定 128。）点流程里的任务时，它的线程在右栏打开、替换频道，顶上有“← i14 频道”，一次只看一个对话。
2. （用户 2026-12-02 已答：«可以»，决定 128。）“代码”一次看一条线：按分支选，看它相对基线的改动或其中一个提交；左边改动的文件树、右边 diff，沿用现在的代码视图；没有仓库的线不出现。
3. （用户 2026-12-02 已答：«可以»，决定 128。）中栏除了“流程 / 代码”，再加第三个切换“agent”：左半是这个 intent 的 agent 列表，右半是选中 agent 的输出。
4. （用户 2026-12-02 已答：«提议 4： 行»，默认打开待办。）选中项目时，中栏只放项目自己的东西：跨 intent 的合并请求、待办（就是路线图，决定 129）、manager 和它的输出；不再列 intent。中栏的切换“合并 | 待办 | manager”默认打开待办。
5. （用户 2026-12-02 已答：«行»，决定 128。）“需要你”放在右栏，作为“对话”旁边的第二个选择；标签上不带数字（用户 2026-12-02 后来定的）。
6. （用户 2026-12-02 已答：«行»。）已读位置只推进到“这之前发给你的消息都在屏幕上出现过”的那条；没看到的那条会挡住它。
7. （用户 2026-12-02 已答：«第7 行»。）窄屏（小于 960 px）一次一栏，底部一条栏“项目 / 工作 / 对话”，默认先显示对话。
8. （用户 2026-12-02 已答：«行»，决定 128。）任务的名字用 `i14#5`（intent 编号 + intent 内从 1 起的任务号），名字里不带线；intent 写作 `i14`；这只是页面上的画法。agent 拿到的和能发的都只有完整的 36 位 id，从第一天起就是这样（决定 133，用户 2026-12-02：«给agent的，和允许agent发的都长id only比较好吧？»；2026-12-13 再次确认：«a»）；短写法只在页面上显示。
9. （由决定 133 回答，取代原提议：agent 看到的和写的都只用完整 id；`i14#5` 只是页面对 id 的画法，页面把 id 画成小块，你在输入框里打的名字在发送时换成完整 id；命令行、chat 的 post 和后台逻辑都不变。）
10. （用户 2026-12-02 已答：问了«unit过多颜色不够怎么办»，对 manager 的方案说«行»。改成：线没有颜色，节点上只写分支名；点图例里的一条线，它的节点加深色框、其余变淡；图例可以整个收起成“▸ 8 条线”，页面记住。）
11. （用户 2026-12-02 已答：«行»，照提议做。）agent 输出视图的顶上放“等着给它的东西”列表，按真正的投递顺序列出（种类、谁发的、第一行、等了多久、回来过几次、为什么卡住），默认折叠成一个数字。不写第几位（用户 2026-12-09：«不写»；列表本来就按处理顺序排）。
12. （用户 2026-12-02 已答：«行»，按 manager 的修改。）agent 和系统发给 agent 的消息，只在投递还没结束（未送达、处理中）或以失败结束（没有生效、无法确认、带原因的未送达）时显示状态，用更淡的写法，没有“收回”；已生效的什么都不显示。你自己的消息一直显示完整的状态行。
13. （用户 2026-12-02 已答：«按你的»，按 manager 的修改。）“只停这一轮；等着的消息会接着给它”不是按钮旁的固定文字，而是按钮在悬停和键盘聚焦时的提示，并且只在有东西等着给这个 agent 时才出现；没有等着的就没有提示。
14. （用户 2026-12-02 已答：«行»，照提议做。）左栏第一层点一个项目，既进入第二层，也同时选中这个项目（中栏显示项目、右栏显示项目频道）；返回第一层时中栏和右栏不变，直到再选别的；第一次打开、没有上次的位置时，中栏写“选一个项目”。
15. （用户 2026-12-02 改了，不再是提议：左栏底部一行只放“机器”和“设置”两个按钮；“＋ 项目”放到第一层项目列表的标题行。）
16. （用户 2026-12-02 已答：暂时要。写成“其他项目 1”，不靠悬停说明。）
17. （用户 2026-12-02 已答：«17 行»。）窄屏底栏上“需要你”的数字放在“项目”上，是所有项目的总数；“对话”上不带数字，和宽屏右栏的标签一致。
18. （用户 2026-12-02 已答：«18 行»，你点“开始”后页面选中新草稿；manager 开始的待办页面不动（你问了«让manager开始他的时候呢»，决定 134），两种情况都在项目频道留一张记录卡。）在待办上点“开始”后，页面直接选中新建的草稿 intent（左栏选中它，中栏显示它空的流程和“委派到机器才开始”，右栏显示它的频道）。
19. （用户 2026-12-02 已答：«行»，按 manager 的修改，决定 135。）待办列表下面折叠一行“已归档 (N)”，展开后按归档时间倒序列出已归档的待办；每条有“恢复”，恢复后回到待办列表的末尾（你和 manager 都能做，权限和归档一样）；不能直接从这里开始。
20. （用户 2026-12-02 已答：«agent视图保持原样吧， 对话里的长id才自动转换 怎么样»。）agent 输出视图照 agent 写的、运行的原样显示，完整 id 都是文字，里面哪儿都不画小块（命令、输出、它自己写的话和思考都一样）；只有对话（频道和线程里的消息、卡片）把完整 id 画成小块。一条规则：对话把 id 画成名字，输出是记录。
21. （用户 2026-12-03 已答：«行，按你的»。）一条规则：消息正文里的 id 画成名字；代码里（围栏代码块或行内反引号）的 id 照原样显示成完整 id，可以照原样复制；在代码里的完整 id 上悬停会提示它是哪个任务 / intent / agent（名字和标题；读不到时写“不在这里”）。
22. （用户 2026-12-03 已答：«ok»。）收件人只在一个地方选：输入框前的小块（点它，或在输入框最前面打“@”，打开选择器）；正文里用“@名字”提到的 agent 只是引用：画成小块、发送时存成引用，不叫起它，也不改收件人；直接写名字（不带“@”）只是普通文字，照打的原样发出（用户 2026-12-10：«a»，取代这里原来的“不管是打“@”还是直接写名字”）；输入框下面一行写明谁会收到。
23. （用户 2026-12-03 已答：«可以是可以»。）README 5.3：没有任何列标记 spike；分支前缀就是工作的种类，不在 `feat/`、`fix/`、`chore/`、`spike/` 之内的分支会被拒绝。

## 21. N4 in full: the slices, the API, the client

The plan of N4, in the form of [sidecar.md](sidecar.md) section 14. Sections 1 to 19 say
what the page is; this says in what order it is built, on what, and how each part is
accepted. The client's own rules are in [client.md](client.md). Names of files, routes,
types and tests are **[two-way]**. **PROPOSED, not confirmed** marks a proposal of the
manager's the user has not answered; **OPEN n** is a question for the user (21.9).

### 21.1 Where N4 starts

**At N4's start, on `next`**: the store and the unit; the chat
crate (`post`, `read` back from the newest, `full`, `beginnings`, `unread` as counts,
`mark_read`, `request_void`, `subscribe`); `access` (tokens, principals, `authorize`);
`projects`, `work`, `merges` (the commands of W1 to W17 and T1 to T13 as functions, their
paged reads); `delivery`; `agents` (the consumer, the real runtime, T14 to T17, `show`,
`list`); the sidecar crate with the fake harness; `http` with **one route,
`GET /api/sidecar`**; `node`, which only tests start.

**Not there, and N4 cannot be built without it:**

| Missing | Needed for | Built by |
|---|---|---|
| Every route but `/api/sidecar`; sign-in with the account's password (21.2 rule 2); the change stream; the page's files served | Everything | A1 |
| An executable that runs `node`; the generator of [perf.md](perf.md) section 5 (`small`, `year`) | The page's development, its tests and every measurement | A0, and each later slice for its own tables (21.3) |
| **`inputs`** ([code.md](code.md) 4.3): gate answers with their receipts, `approval` and its answers, sweeps with their receipts. At N4's start there was no module, only the stand-ins `node`'s caller gave (`Unbuilt`, `Others`; `dev::stand` from A0) | The user's post, take back, a gate's answer, an approval's answer, the user's stop and close, a sweep: W22, W25 to W30 | A2 |
| Chat's four reads of section 19 item 1 | Jumps, catching up, the unread rows | A3a |
| `delivery`'s reads for the page; names by id and by number; needs-you counts | The conversation's states, "needs you", the left column's numbers | A3b |
| Output pages and the output notice for the page; an agent's situation (5.3's table); `metrics` | The agents view, the machines | A4 |
| A line's diff and commits; attachments (a table and bytes on disk) | The code view; files on messages | A5a; A5b |
| To-dos as decisions 129 to 135 made them, an intent's size (the code has the earlier to-do: a text and "done") | The project's to-dos, the left column's size | A6 |
| The routes of the agents' commands (T-rows; the functions exist) | A scripted agent that acts through the real entry, without which no test can make a task change under an open page | A8 |

Two of these are owed by earlier segments and land here because the page is their first
user: `inputs`, the routes and the generator are N1's by README 9.1 and were never built;
"approvals through `inputs`" and the output reads are N2.5's by sidecar.md 14.1.
**N4 builds them** (A2, A4), on the fake harness. **N2.5 stays as the acceptance of what
only a real harness can show** (21.3's last row): it builds nothing of the services, and
it is not closed by a card drawn from a generated row. The new command line (`cli`) and
`brief` are **not** N4's: they need the routes A1 and A8 build and nothing of the page;
they are the cutover's.

**N4 is one computer.** What a second machine adds is [services.md](services.md) 11.3's
steps 5 to 8 (21.5).

**Rules every slice keeps:**

- 21.2's four rules.
- Each slice is its own branch from `next`, mergeable alone, with the whole suite green:
  `cargo test --workspace` and the page's tests. Until the cutover that was also the old
  page's `pnpm test`, and the old system on `next` was not touched except where a table says so.
- **Only before the cutover** may a schema change edit the first schema and regenerate
  its saved SQL. From the day `next` replaces `main`, changes to the main, output or
  machine database require a new version and an upgrade step. Changes to the sidecar
  schema require a new file format. Never upgrade existing sidecar files in place
  ([data.md](data.md) section 5).
- **The page gets its data only through `/api`** (decision 141) **[one-way]**: relative
  paths, nothing put into the HTML by the service, nothing read from the process, the
  files and the API under one origin. So the page's files, and later the layer that serves
  its data, can be split out without changing the page. It also decides the sample data:
  **the page has no mock mode**; `dev:mock` and `mock/demo.json` are gone, and the demo is a
  profile of the generator (`demo`), read through the real services.
- A dependency before hand-written code (code.md 4.1), each named in its delivery.

### 21.2 The API

Section 14 lists the calls; this fixes what they share and what each slice adds. A handler
takes the parameters, calls one module function, and turns the result into an answer
(code.md 4.3); what one view reads from several owners is assembled by a module, not by a
handler:

- **`views`** (new, a row for code.md 4.3; owns nothing, as `brief`): one read view, the
  owners' read functions, one answer. **The words and the reasons of section 9 are
  one function here** (P3), tested against section 9's tables row by row; the answer
  carries the word and the reason as codes, and the dictionaries hold the text.
- **`files`** (new, a row for code.md 4.3): the `attachment` table and the bytes on disk;
  material `server/files/store.rs` (`target.rs` is the old attachment rule's, moving
  files, and is not carried over: no rule removes or moves an attachment).

**Four rules, each said once here.** Sections 21.3 to 21.8 apply them and add no case of
their own.

**Rule 1. A response is authorized part by part, never as a route [one-way].** A response
is a **base**, read by one R-row, and **named additions**, each read by a row of its own.
A caller who may not read the base is refused. A caller who may read it gets the base and
exactly the additions its principal may read; **an addition it may not read is absent
from the answer** (no key: not null, not empty, not zero), and never refuses the whole. A
route is only a spelling (permissions.md rule 9): the page and an agent's command line
call the same route and each gets its own parts. `views` asks `access` once per part, in
the read's one view. The parts of every response that has an addition:

| Response | Base | Additions: row, who gets it |
|---|---|---|
| `projects`, `projects/{id}/sidebar`, `needs`, `unread`, `inputs/{id}`, `agents/{id}/waiting`, `changes` | R1, R15, R24, R22: the user's alone; any agent is refused | — |
| `projects/{id}` | R2 | Its repositories: R2a |
| `projects/{id}/repositories` | R2a | — (a teamlead and a worker have R2a and not R2: with the project as the only base they could not read what is theirs) |
| `intents/{id}` | R4 | The team: R5. The lines: R6. Their merge requests and results: R9. The counts of tasks by state: R7 |
| `intents/{id}/tasks`, `tasks/{id}` | R7; **for a blind worker R8**: its one task, and every other object named there as its id only: no names, no cause | A gate's answers with their words (section 9): R24 (the user) |
| `chat`, `messages/{id}`, `messages?ids=` | R14: the messages the scope reads, **what the message itself holds** (author, recipient, text, and for a card which kind of record it shows and that record's id), their attachments' rows (R16 is the message's own right), the reply counts | **The record a card shows is never the message's: it is a part by the record's own row, object by object.** It carries what the card draws and no more (`TaskCard`, `FindingCard`, `TodoCard`, `RulesCard`, `ScheduleCard`: none of its texts, notes or answers, which are its own read's). **A list carries each record once, in tables by id beside the messages (`records`: tasks, findings, to-dos, rules, schedules, approvals), and a message's card names it by kind and id**: a long title is sent once, not with each of its notices, and while the answer is made a record is read once and held once, also a review that only its findings' cards need (it is then no part of the answer). The same in `needs`, `unread` and one message. The page gives each message its record as the answer comes in (`api/messages.ts`): nothing after that knows of the tables. An approval's row, options and answers: R10 (its whole request: R11, its own route). A gate's task: R7 (its answers, R24, are in the task's own read). A version of the project's rules or a suggestion: which of the three texts it is of, R2b (the user); whether it still waits is that read's. A suggested schedule: what became of it, R28 (the user). A caller without the row gets the card's kind and id and no more: a worker reads its intent's threads (chat.md 5), and another worker's approval is posted there. Each message's delivery (the word, the reason, its place and wait, the time in progress, the agent's facts beside it, the take-back request): R24 (the user). The names map: each entry by the row of what it names (R4, R7, R12), and "not here" for what the caller may not read; a blind worker gets the ids as written and no entry (R8) |
| `approvals/{id}` | R10 (the row and its answers' deliveries) | — (the whole request is its own route, R11) |
| `agents`, `agents/{id}` | R12: the row, and section 5.3's situation as far as the row and its machine's observations give it; **never what its last close found** | The user's stops and closes, what waits, that it is held at an unconfirmed message and how many wait behind it: R24 as widened (the user). What its last close found (the processes it ended, left alive or could not tell) and the leftovers' count: R19 (the user; a teamlead for an agent of its intent) |
| `agents/{id}/processes`, `machines/{id}/processes` | R19 | The sweeps that are not final, with their words (section 9): R24 (the user). Output files' sizes: R13, per agent. What the read could not read, line by line: the user; anyone else, only that the list is not complete |
| `machines` | R3, with each machine's harness rows (R3's own) | — |

**One serializer per response, over the parts `views` read**: the base's serializer holds
the base's fields only, by name, and each addition is put in by the part that read it.
A refusal names its row (`params.row`): the row the action was refused under, or the rows
that could allow it (a chat scope's refusal: R14).

Every such response has one test, in the slice that builds the response: the same object
read **as the user, as a worker of that intent, as a worker of another intent, and as a
blind reviewer**, the whole answer
compared key by key with what that principal's rows give, the absent parts asserted
absent. For a card: two workers of one intent, and what the second gets of the first's
approval through the thread is what it gets by asking for the approval, nothing. permissions.md gains nothing for this but the two changes below (R15, R24).

**Rule 2. Sign-in [one-way]** ([services.md](services.md) 4.2). **The user is whoever
holds a session of the page; a session is got with the account's password and no other
way.** The user has no token.

- **Where it lives**. The page service checks the account name and password
  with RustCrypto argon2 and keeps its own sessions ([services.md](services.md) 4.2).
  The terminal command sets the password through the data service.
- **The form**. At `/sign-in` show “Account name”, “Password” and “Sign in” with
  labels, keyboard submission and `username` and `current-password` autocomplete.
  Show the setup command. Only the script sends the two values, once as JSON to
  `POST /api/sign-in`. The form has no action and the shell forbids native submission.
  Keep the name and clear the password immediately. On a refusal focus the password.
  The same message covers a missing account, wrong name and wrong password.
  A network, service or storage failure has its own message. On success keep the
  returned token in this origin's local storage and open the home view.
- **A session** is a row of the main file. It ends after 30 days without use, at a
  sign-out, and when the password changes. A restart ends none. **A session's end ends its
  streams**, and standing is read in the unit that acts: a request whose session ended
  before its write is refused. A stream is registered first and its session read live
  after, in one step, so a stream and its session's end cannot miss each other.
  Before each pending notice and at each 15-second keepalive the service reads the
  session again without renewing it. An idle stream ends by the next check. A read
  failure ends the stream too. The service logs the first reason it ends a stream
  (including an orderly `Node::stop`; a process ended by a signal writes nothing)
  or refuses one at either stream limit, without the session token.
  A request from another tab can keep the session live.
- **The command line carries nothing of the user's**, on any machine. Everything only the
  user may do is done on the page.
- **Not signed in**: every route but the public ones answers "not authenticated", and the
  page shows its sign-in form. The client's window is one more browser
  ([client.md](client.md)): the page knows nothing of it.
- **How the session travels** between a browser and the page service: **the credential
  is carried in a request header the page's script sets, and the browser does not send it
  on its own**.
  The adversary is another site open in the user's browser, or a program on another local
  port. No address ever carries it.

**Where the page is reached from**:

- The page service listens on `127.0.0.1` of the always-on machine. **A browser or the
  client on another computer reaches it through an ssh forward of that port**, on any
  local port, which the user makes himself until decided otherwise
  ([services.md](services.md) 12; OPEN 9).
- **What the guard is.** **No cross-origin header is ever sent**, so a script of another
  origin cannot read an answer. Nor can it make a request act as the user: its request
  carries no credential, since the browser does not send it on its own. **A request's
  `Host` is `127.0.0.1`, `localhost` or `[::1]`, with any port**, or it is refused: the
  page is then never served under a name someone else controls, where a user could be
  asked to sign in. **Every API answer carries `Content-Security-Policy: default-src 'none';
  frame-ancestors 'none'`**, the framework's refusals too, beside a policy of its own (an
  attachment's `sandbox` stays): one that is ever a document loads and frames nothing.
- **Public without a session**: the page's static files and the sign-in. Every other route
  answers "not authenticated".
- **The static files are the build's own names only**: the web build is compiled into
  every build of the service, the development one too, and a name is looked up in the list
  the build made, never handed to the filesystem; each is served with its own content
  type, and a name the build does not hold is not here (404). Before the build exists the
  shell says that the page is not built.
- **The listener's budgets**: each request's head within 10 s including the idle wait.
  At expiry on TCP or the Unix socket, hyper gets one nonblocking read of the bytes
  already queued. A complete head is served. An empty or incomplete head gets no
  further read and no extra time. The body must arrive within 10 s and be at
  most 1 MiB (a post's: 14.2), at most 512 connections at once, each counted for its whole life, at most 8
  open streams per session and 64 in all; a subscriber is removed when its stream ends.
  **Every refusal leaves in the API's shape**, the framework's own too (a method not
  allowed, a path that does not decode, a body too large).

**Rule 3. A slice's acceptance uses only what is merged before it.** A test never passes
on a stand-in for a part that is not built: such a test belongs to the slice that merges
the last part it needs. 21.3, 21.4 and 21.8 follow it: every slice has "written from" and
"merges after", and a slice split in two (a, b) is two merges.

**Rule 4. Only a conversation and an agent's output are read in pages, and a page's
position names what it counts in [one-way]** ([services.md](services.md) 4.3, S8). Every
other read answers whole, in one read, **but a line's diff**: it is a read the machine that
holds the checkout answers ([services.md](services.md) 6.4), with no natural bound, not
one of U8's lists of records, and is paged by file in one snapshot (14.1).
A page says **where it was read up to**, in terms
the next request gives back; going on from a position never skips what was there. The
reader goes on, one request in flight, **until an answer says it reached the end**: never
"once". What it applies to:

| Read | Its position, and what "the end" is |
|---|---|
| A conversation (a channel or a thread) | `pos`, given to a message when it is written; with one writer it only grows. Back: before the first `pos` the list has; on: after the last. A page says `older` and `newer`; **`newer` only when more remains, so that no `newer` is the end** (chat.md 4) |
| A conversation around a message | **The message is in its page, wherever it is**, with the `pos` to go on older and newer. Unreadable or elsewhere: "not here" |
| Catching up (a tab shown again, a connection back, a gap) | Forward from the last `pos` held, page after page, until no `newer`. A notice during it makes one more read after it (14.3) |
| The unread rows | By conversation (a channel, then a thread), and by `pos` inside one: **oldest first inside a conversation**. Section 7.2's "oldest first" holds for gates and approvals, and for messages inside a conversation (decided by the user 2026-12-09: one list over every place, by conversation) |
| An agent's output | A tagged position for this agent and direction, with file, generation and `seq` (skipped frames included). At the end it also records which writes the reader has seen. Earlier starts can still receive rows. A catch-up split across pages fixes its upper bound until the last page ([data.md](data.md) 6.1) |
| The change stream | It has no position, so **every connection is a new subscription**: the service registers it, then sends its first event; the page, on every first event (the first connection and each one after a loss alike), reads every open view again. A change committed while no connection was open is then read, whatever followed it |

**Conventions** (A1 builds them; every later slice uses them):

| | |
|---|---|
| Who calls | The page's session (rule 2) or an agent's token. One `Caller` is made at the entry and passed to the module function, which authorizes as its rows (rule 1) |
| A refusal | One shape: what it was (not authenticated 401; refused, with the row, 403; not valid or not in the state, 422; not here, 404; **a fault that may pass, 503; a broken store, 500**: two kinds, as `Fault` has them), **a stable code**, its parameters, and the service's own English sentence. The page shows the dictionaries' text for the code, and the service's sentence when the dictionaries have none. The modules' errors are sentences today: each slice gives a code to the refusals its routes can meet |
| A page | Rule 4: a conversation's and an output's only, and a line's diff by file. Limits are clamped as section 14.1's "Bound" |
| A write's answer | The row it wrote, as the caller reads it now. **After the commit the answer is never a failure**: when the read for the reply fails, the answer says what was written and what could not be read (`written`, `not_read` with the refusal) |
| Writes | **One `POST` per act of the user**, naming the exact target (P4); a post carries the page's draft id (P5) **and its files**: W32 and T20 are parts of the post, authorized as their rows inside it, never a request of their own. `files` writes the bytes first, under their hash; the rows and the message are one unit. A post refused or lost leaves bytes no row names, which nobody can read (R16 reads rows) and the next start removes. The same draft id again is the same message, its files once. The same bytes under two messages are two rows, each read by its message's right |

**The one push channel**: `GET /api/changes`, server-sent events (R22).

- Rule 4's row. The first event names the stream. The keepalive carries nothing; the page
  takes it, as any byte, for a sign of the service (11).
- **A notice carries only the kind of what changed** (P6; [services.md](services.md) 4.3).
  One pending notice per subscriber: while the page is slow, notices join (kinds by "or");
  nothing queues. **On the wire [two-way]**: `{"kinds": [...]}`.
- **An agent's output** changing is a kind like any other: each open output view reads
  after the last position it has (14.3).
- The service's subscribers are fed by each owner's `watch`, which `node` connects once
  (code.md 4.5). Nothing polls.
- Known limit: a browser allows six connections to one origin on plain HTTP, so about five
  tabs of the page in one browser. Not handled.

**The routes, by the slice that builds them.** Section 14.1's names; "exists" means the
module function is on `next`.

| Slice | Reads | Writes |
|---|---|---|
| A1 | The static shell and the sign-in; `session`; `projects`, `projects/{id}` and its repositories, `projects/{id}/repositories`, `projects/{id}/sidebar`, `…/intents?state=ended`; `intents/{id}`; `intents/{id}/tasks`; `tasks/{id}`; `projects/{id}/merges`, **by a new named read of `merges`**: every request of the project, whole, in the order by one key (its intent's rank, then the request's id); `agents`, `agents/{id}`; `chat` back from the newest, `messages/{id}`, `messages?ids=`; `machines`; `changes`. Each with the base and the additions that exist | W1 to W17 (exist); W24 mark read (exists) |
| A8 | — | T1 to T17 (exist) |
| A6 | `projects/{id}/todos`, open and archived; an intent's size in every intent read | W18, W18a; size in W8 and W9 |
| A3a | `chat` with `around` and `after`; the reply counts; `unread` | — |
| A5a | `lines/{id}/diff` | — |
| A2 | `inputs/{id}`; `approvals/{id}`; the additions R24 gives to `tasks/{id}` and `agents` | W22, W23, T18 and T19 by one post function (none exists: only the modules' own notices post today); W25; W26; W27; W28; W29; W30 |
| A5b | `attachments/{id}`; the attachments' rows in a page | W32, T20 in the post |
| A3b | Each message's delivery in section 9's words; the names map; `names`; `needs`; the counts in `projects` and `sidebar` | — |
| A4 | An agent's situation and what waits; `agents/{id}/waiting`; `…/output`; `…/processes`; `machines/{id}/processes`; `machines/{id}/load`; `approvals/{id}/request`; the output's notice on `changes` | — (W33 and W34 are not in N4: no order is written for a step that does not exist; the buttons come with N2.6 and N3, which carry them out; the user, 2026-12-10) |

**The requirements that change fixed files.** Each is written into its file by the slice
that builds it, as that slice's first commit, and reviewed with it.

1. **[chat.md](chat.md) section 4 (A3a).** All additive, on the indexes that exist.
   - `read_around(view, scope, place, at: MessageId, limit)` and
     `read_after(view, scope, place, after: pos, limit)`, as rule 4 has them; `Page`
     gains `newer`.
   - `unread_messages(view, scope, within, after, limit)`: **which messages** is the
     reader's own read positions (R15); **each row** is read as any message (R14).
     `within` is one place, one project, or all. Order and cursor: rule 4. Its plan is a
     range of the mention index, shown on `year`.
   - A root in any page carries `replies`: the count of its thread on the place index.
     Measured on `year` with the 800-reply thread and the twenty over 300 on one page;
     if that misses item 3 the count is kept by chat (a derived table, code.md
     checklist row 2), not before.
2. **[code.md](code.md) sections 4.5 and 4.6 (A1).** A notice carries only the kind of
   what changed, and the store reports nothing more of a write; paged reads are a
   conversation's and an output's only ([services.md](services.md) 4.3).
3. **[permissions.md](permissions.md) R24, widened (A4), and R15 (A3a).** R24 gains: "for
   an agent the user may read (R12): every delivery of it that has not ended, whoever
   sent it, with its kind, its sender, its first line, its place, how long it has waited
   and its state; and the user's last stop and
   last close of it that ended." R15 gains: "and which messages those are, in pages; each
   is then read by R14." Allowed, both: the user. Rule 1 is added to its section 1.
4. **[presentation.md](../ui/presentation.md) (P1).** Three rows of its colour table:
   violet (`--you`), "what waits for you, and where you act" (no longer "what you
   picked"); orange (`--hold`), "look at this: it cannot be confirmed, cannot complete or
   cannot be reached"; the ink mark (`--ink`), "what is picked, and focus". **And its
   section "States"**, which says the opposite today (keyboard focus and selected both a
   violet ring): focus is an ink ring, selected is the ink mark, and its examples and
   tokens with them. The old page kept drawing a selection in violet until it
   was deleted.

### 21.3 The slices of the API (Rust)

Tests are in Rust, through the real entry: a real `node` on a temporary data directory and
a free port, data made up through the owners' own functions, agents on the fake harness;
never the user's data or a running service.

**One commit before the slices run beside each other** (A1's first, merged by itself):
the places every later slice adds one line to, so that two slices never write the same
function. `http/` as a folder with its table of routes; what `node` gives the entry and
its list of the modules' schemas; `lib.rs` naming `views`, `files`, `metrics`, `dev` and
`inputs` as a folder; `views/mod.rs`, one line a view. After it, a line in one of those
lists is the only thing two slices both touch.

| # | Builds | Where | Written from · merges after | Size |
|---|---|---|---|---|
| **A0** The dev service and the generator | An executable of the development build, `workriver-next` (a `[[bin]]` behind the `dev` feature): `serve --data` runs the data service and `machine --data` runs the machine service in another process. Both read `workriver.json` (services.md 10), made by `seed` if absent. The development build's optional `--port` sets the page port for this run of `serve`, or the listener shared by sidecars and agents for `machine`. Tests wait for the page and the machine's binding. `seed --profile empty\|small\|year\|demo --seed N` registers this machine and the fake harnesses (`--harness NAME=PATH` supplies a program for one adapter instead) and writes **the tables that exist** through the owners' functions, and the output files. Ids and times come from the seed: the owners make ids and SQLite reads the clock today, so A0 gives both a source the generator sets, under the feature | `crates/workriver/src/bin/`, `src/dev/` (new); `ids.rs`; `tests/node/stand.rs` (moved) | Now · anything. **No file is shared with N2.3, and one interface is**: how a sidecar is launched (on N2.3's branch the fake host takes the inherited lock's descriptor as a second argument, and the service's entry clears the process's marker before it starts a thread). **Whichever of the two merges second adapts A0's entry to it**, builds the `dev` feature and runs A0's real-child test again; the suite builds that feature from A0 on | M (about 1,500 lines with tests) |
| **A1** The entry | The commit above. Rule 2: sign-in with the account's password, the sessions, what is left of the guard. The refusal's shape and the modules' codes. Paging on the wire. The static shell: **A1 owns `frontend/web/next.html` and the sign-in form in it**, and the embedding of the build; P1 fills the rest. `changes` by rule 4. The handlers of 21.2's A1 row, each by rule 1 | `http/` (the present `http.rs` becomes `http/sidecar.rs`), `node.rs`, `merges/` (the one new read); a `code` beside each refusal in `projects`, `work`, `merges`, `agents`, `access` | A0 · A0. Its `node.rs` change is the first commit's alone; the close-and-sweep slice (N2.3) edits that file too, and whichever merges second rebases over a list | L (about 3,800) |
| **A8** The agents' routes | One handler per row T1 to T17. The fake harness's script gains one line, `call METHOD PATH JSON`: the scripted agent calls the API with its own token. Both builds call the machine service. It keeps writes (M6), answers R25 and forwards other reads | `http/`; `workriver-sidecar/src/testing.rs` | A1 · A1 **and N2.3** (N2.3 rewrites 353 lines of `testing.rs`) | S to M (about 1,000) |
| **A6** To-dos and size | `todo` as [data.md](data.md) 6.1 has it, W18 with archive and restore, W18a in one unit across `projects`, `work` and chat (the record card; the unit is put together in `projects`, which `node` gives the other two), R21 in both orders; `intent.size` in W8, W9 and every read. The generator's to-dos | `projects/`, `work/`, `dev/` | A1 · A1 | M (about 1,500) |
| **A3a** Chat's reads | 21.2 item 1 | `workriver-chat`, `http/` | A1 · A1 | M (about 1,500) |
| **A5a** A line's diff | A line's diff against its base and one commit's, and a line's commits, by `workriver-scan` in the repository's place on the machine that holds the checkout (`projects::places`), R17 | `views/diff.rs`, `http/` | A1 · A1 | S (about 800) |
| **A2** `inputs` | The module of code.md 4.3, whole: its tables and port (the stand-ins of `dev::stand` and `node::Unbuilt` go); **the post** (`access` builds the scope and the routing; the message and its delivery are written in one unit, [services.md](services.md) 6.1); the take-back request; gate answers and sweeps taken up in order, with their receipts; an approval made, settled and gone from the sidecar's notices, **the live notice and the replay of what a connection missed** (a `hello` carries no requests); **`work`'s and `merges`' question "is an approval pending" answered by `inputs`** (`work::Others::pending_approval` is a stand-in's flag until here, so W17 and T1 are tested against no request). The sweep itself is N2.3's: A2 writes the sweep's row and its receipt. The generator's approvals, the user's stops and closes, sweeps and gate answers | `inputs/`, `agents/mod.rs`, `agents/consumer.rs`, `delivery/`, `work/mod.rs` (`Others`), `node.rs`, `http/`, `dev/` | A1 · A8 **and N2.3**. Never beside a slice that edits `agents/consumer.rs` or `agents/mod.rs`: before it starts, the changed paths of every open branch are listed (`git diff --name-only`) and the overlap is put in order | L (about 4,800) |
| **A5b** Files | `files`: the table, the bytes, the post's part (21.2's "Writes"), R16. The generator's attachments | `files/`, `inputs/` (the post), `http/`, `dev/` | A2 · A2 | S to M (about 1,200) |
| **A3b** The page's joined reads | In `delivery`, the reads of code.md 4.3's row that a message needs (a thing's state, a waiting message's place and wait); in `work` and `agents`, reads by a set of ids, an intent by (project, number), a task by (intent, number), a count of tasks by state; `views`: a conversation's page with its additions, `names`, `needs`, the counts. A manager's approval, which has no intent, counts for its project | `delivery/`, `work/`, `agents/` (reads), `views/`, `http/` | A1 · A6. **Built beside A2** (the manager, 2026-12-09): whichever of the two merges second adapts to the other; A3b merged first, without approvals, and A2 adds approvals to `needs` and the counts | L (about 3,000) |
| **A4** Agents and machines for the page | An agent's situation by 5.3's table (rows 1 to 3, 8 and 9 from the observations of the agent's machine); the reader's `through` (rule 4) and the output's pages with `raw`; the output's notice; an agent's and a machine's processes and the sweeps not final; `metrics` as a module (code.md 3), read in the process; an approval's whole request; R24 widened, with `delivery`'s reads of an agent's hold and its waiting list | `workriver-sidecar/src/file.rs`, `agents/` (reads), `metrics/`, `views/`, `http/` | A2 · A2, A3b **and N2.3** (its process read; it edits `file.rs` too) | L (about 3,000) |
| **N2.5**, kept | **The integration acceptance of sidecar.md 14.1's N2.5 row, which no slice above can pass**: a real Codex's option sets through the card and back; a `question`'s form answered whole; a `denied` request's minute, after which `team finish` and `intent done` are no longer held. Nothing is built in it but what those tests find | Tests | · N2.4, A2, A4, P6 | S |

**What the generator holds, and since when** (so that no slice measures on a shape that
is not there):

| In the profiles from | Tables and files |
|---|---|
| A0 | Projects, repositories, machines, intents, teams, lines, tasks, findings, evidence, merges, messages with their order and read positions, agents, deliveries of messages, output files (every row kind sidecar.md fixes, real harnesses' kinds included, as rows) |
| A6 | To-dos, sizes |
| A2 | Approvals of every kind, answers, the user's stops and closes, sweeps, gate answers: `year`'s thirty intents that need the user are whole from here |
| A5b | Attachments |

"Twice with one seed" compares **what was generated**: every row and every output
row, ids and times included, since both come from the seed. It does not compare the
database files byte for byte. `year` is whole after A5b; a number measured on it before
then says which of this table it had.

### 21.4 The slices of the page

**Where the page lives: `frontend/web/src/next/`.** It holds the page's own folders (`app/`,
`api/`, `projects/`, `intents/`, `chat/`, `agents/`, `code/`, `machines/`, `attachments/`,
`attention/`), with the entry `next.html`, which `http` serves at `/`. What it is built on
is beside it in `frontend/web/src/`, one copy ([code.md](code.md) 4.4). Until the cutover the
old page stood in the same package, with the entry `index.html`, and used that copy too; its
entry, its folders and what only it used are removed (section 2 names the one part that
stays). **Moving `src/next/*` up one level, which this section put at the cutover, was not made
with the removal**: the folder, `next.html` and the paths in these files stand. Turned down at the time: a new directory `frontend/next/` (the kept half would be copied
and drift for weeks); rewriting in place (the old page's tests and the old binary's page would
break on `next` before the cutover removes them).

**What is kept imports nothing of `src/next/`**, but for a test. A kept folder may import kept folders only.
The sign-in is the page's own form and API. The caller supplies the chips' lookups.
The entry's module graph is tested for the absence of mock mode (decision 141).

**Reused, adapted, dropped**: section 2's table, and here what it does not say. This table too
is the plan as it was made; what there is now is in [code.md](code.md) 4.4. Of its first row
`attachments/`, `machines/format.tsx`, `api/http.ts` and the load log are not in the tree (a
message's files are `src/next/attachments/`), nor is `lib/text-drafts`. P0's result was another
layout library, `@dagrejs/dagre`.

| | |
|---|---|
| As is | `ui/`, `lib/`, `theme.ts`, `index.css`'s tokens, `attachments/`, `content/diagram/`, `agents/Mark.tsx`, `attention/{sound,notice}.ts`, `machines/format.tsx`, `api/http.ts` and the load log |
| Adapted | `content/Chips` (above); `content/{Markdown,Prose}` (the chips of 3.4; the bare URL, below), `work/{Nodes,layout,Findings,GateForm}` → `intents/` and `chat/cards/`, `agents/Agents.tsx`, `machines/{Machines,Settings}`, `attention/NeedsBar` |
| Dropped at the cutover | Section 2's list, and `mock/`, `api/{actions,terminal,session}.ts`'s old calls, `app/App.tsx`, every `select.ts` over the old whole-state snapshot, and the old `code/` whole (P4 wrote `src/next/code/` anew: the old one reads the old page and draws diff2html's HTML). `@xterm/xterm` leaves this package: it is the client's ([client.md](client.md)) |
| New dependencies | `react-virtuoso` 4.18.24 (MIT; chat.md 9; for the agent's output, the left column and the code view's diff list; as published, with no patch: the user's decision of 2026-12-13, which accepts that the output may move some pixels when an older page is put above; the output's `lib/place.ts` sets one property that its scroll handler reads and its types do not name, `suppressFlushSync`); `@shadcn/react` 0.3.1 with upstream's unmerged correction, from a fork (below; MIT, no dependencies, its message scroller 21 KB minified, 6.6 KB gzip; chat.md 9; the conversation's list scrolls with it, the user's decision of 2026-12-13; its registry wrapper `ui/primitives/message-scroller.tsx` as shadcn adds it, less its button (unused; its texts were literals, not the dictionaries'), with the items' `content-visibility: auto` turned off where the list draws them: with it a jump to an old message ended out of view in Chromium, and the way back down read a page twice); `linkify-it` 6.1.0 (MIT, +4.4 KB gzip; decision 147); `eventsource-parser` (MIT; the stream is read by `fetch` with the session's request header (21.2 rule 2), since the browser's `EventSource` sets no header); `@playwright/test` (Apache-2.0, development only). **`package.json` and the lock file have one writer at a time**: P1's first commit adds them; P0's result, if it is another layout library, is added by P3 |

**`@shadcn/react` is built from a fork**, `path-pass/ui`, branch
`fix/message-scroller-bottom-auto-follow`: the tarball of its release
`shadcn-react-0.3.1-bottom-follow.1`. The source is that of the official 0.3.1 (upstream's
`63c1308d`, whose unchanged build is npm's byte for byte) with two changes:

- upstream's pull request 12782 as it stands, not merged there: at the bottom, a wheel turned
  down or a key toward the newest does not let go of it, nor does a key pressed while editing
  text;
- one condition of ours: nor does a wheel turned only sideways.

Nothing else of upstream's is in it. Its 11465, merged after 0.3.1, is left out: with it, after a
jump to the last message, a small turn up moved the list much further than it was turned, and a
reader back at that message's end no longer got the next one in view.

A release's tarball is never replaced: a new build is a new release, and its address and hash
go into `package.json` and the lock file. **Back to the official package**, once it does both: put
its version in `package.json`, run `pnpm install`, and run `e2e/chat.spec.ts`
(`…_at_the_newest_keeps_the_list_following`, `a_reader_gone_up_by_the_wheel_…`).

Known, in the official 0.3.1 as well; one scroll down to the bottom mends it: the list stops
following when a finger at the very bottom pushes on toward the newest or moves sideways, and
when the wheel is turned up in a conversation too short to scroll and the next message makes it
longer than the view.

- **The dictionaries are split by domain** in P1's first commit (one i18next namespace per
  folder of `src/next/`, three files each), with `app/`'s table of views, one line a
  view: after it, slices built at once edit no file together. The test that the three
  languages are in step runs over all of them.
- **A bare URL** (decision 136): where it ends is the earlier of two answers, the present
  CJK boundary rule (`content/links.ts`, which keeps a link's host whole) and the library's;
  no URL pattern of our own; plain text that is not Markdown uses the same detector. Built
  in P2b, on `linkify-it` (decision 147) with its default options but two: a URL needs a
  scheme of the web (`www.example.com/docs` alone is text; no `ftp:` link, no
  scheme-relative `//host`), and a scheme right after a letter starts no link. `fuzzyLink`
  (off by 6.x's default) is set off explicitly: `main.rs` or `README.md` is no link.
- **Idle cost is designed in, not tuned afterwards** (the present page idles at about a
  third of a core in WKWebView; the report could not name one cause). Nothing runs while
  nothing on screen changes: no animation without a thing in progress on screen (the
  moving dot animates `transform` or `opacity` only, and only while its row is drawn); a
  time that is shown is redrawn by one timer at the coarsest step its text needs (a
  minute; a second only while a denied card's countdown is on screen); a hidden window
  runs none; nothing polls. The change stream's silence has the one timer of an idle page
  (11), hidden or not: it draws nothing, and passes only when the service is silent. **Blocking** (decision 148): left idle in WebKit, the client's
  engine, the page uses at most 1 % of one core; not met is not done. Measured as the
  report did (nothing in progress on screen, 120 s, the last 10 s), in every page slice
  on its own view and in Z on all.

**The tools.** Three kinds of test, and which acceptance uses which:

| Kind | Tool | For |
|---|---|---|
| **[unit]** | vitest with happy-dom, as today (`pnpm test`), the `api/` functions replaced by a fake of the module. The fake is a test's; nothing of it is reachable from `next.html` | Logic and a component alone |
| **[e2e]** | Playwright (`frontend/web/e2e/`), Chromium, against `workriver-next serve` and `workriver-next machine` on a temporary directory seeded `small`, signed in with a test account's password; agents are fake-harness scripts with `call` lines (A8) | Every user action of section 10, one test per row; what a live change does to an open page |
| **[perf]** | Playwright scripts under `frontend/web/perf/`, as perf.md 5 has them (3 warm-ups, 50 valid samples, p95 the 48th; the end of a measurement is "the named content is drawn and can be used", asserted on the DOM), on `year`, in Chromium for the tiers and in WebKit beside it | Section 15's items, each **on the whole view it names** (21.7's table) |

| # | Builds | Written from · merges after | Size |
|---|---|---|---|
| **P0** The layout's number (a measurement; its script is kept under `perf/`) | `@antv/layout`'s dagre on a fixed graph of the large intent's shape (1,500 nodes, 120 lines, edges across lines; the graph's seed and digest kept, and checked against `year`'s once A0 makes it), in a Web Worker, 50 runs, in Chromium and in WebKit, each reported. If p95 is over 1.5 s: the same with dagre's cheaper rankers, then `@dagrejs/dagre`, then elkjs `layered` (EPL-2.0, about 1.5 MB), and the first that holds item 16's blocking tier with the least added size is P3's. **It is the worker's time alone**: item 16 is P3's, from the data to the picture | Now · nothing | S |
| **P1** The shell and the left column | Its first commit (above). `src/next/app/` (the three columns, their widths and folds, the addresses of 3.3, the narrow layouts, the keys of section 13, ⌘K), `api/` (the calls, the stream's client by rule 4 with at most one read per view per 0.2 s (14.3), the load log re-pointed), `projects/` (level one and two, the footer, settings, every action of W1 to W17 on its row), section 11's frames, and the sign-in form (21.2 rule 2); `presentation.md` (21.2 item 4). **The numbers are drawn when the answer has them** (rule 1's shape: A3b adds them), and their test is P6's | A1 · A1 | L (about 4,500) |
| **P2a** The long channel | The list alone over `GET /api/chat` on `year`'s 60,000-message channel: open, page up, jump to a message, catch up forward by rule 4. Measured before anything is drawn on it; the spike met item 3's blocking tier at 297 ms and missed its aim, so the list's mount and its bottom alignment are instrumented first | A1 · P1, A3a | M (about 1,500) |
| **P3** The flow | The goal and note, the line key, the DAG by P0's library in a worker with its placeholder, nodes; a pick sets the address of 3.3 (what the right column then shows is P2b's). A state's change redraws its node and lays nothing out again; a new task or dependency lays out in the worker while the old picture stays | P0 · P1, A8 (a scripted agent changes a task for real) | M to L (about 3,000) |
| **P2b** The conversation | A message with its state line and its place in the line, threads in place of the channel, a task's thread head, the input box (the recipient's chip, names typed, drafts, files), take back, what counts as read, the chips and the hover hint of 3.4, a bare URL, "copy" on every code block (decision 150), the flow's counts | P2a · P2a, **P3** (a picked node's thread, and items 2, 5 and 13, need the flow), A2, A3b, A5b | L (about 3,500) |
| **P4** Code | The line picker, the commit picker, the tree and the diff as today, "newer commits", picked lines with the floating "add to message" and "copy" | A5a · A5a, P2b (the input box) | S to M (about 1,200) |
| **P6** Needs you and the cards | Every card of section 8 in `chat/cards/`; the links and actions in 7.2; the left column's numbers for real; the sound and the notification | P2b · P2b, A4 (an approval's whole request is A4's read) | M to L (about 3,000) |
| **P5** Agents and output | The list, the line by 5.3's table, what waits and the waiting list, stop, close, end processes, the output's rows with windowing, pages by `older`, `newer` and `upto` (rule 4) and the output's notice, a row's raw frame, processes | A4 · A4, P1 | L (about 3,500) |
| **P7** The project and the machines | Merges, to-dos (add, edit, order, archive, restore, start), the manager's view (P5's parts); the machines' cards (W33 and W34 are not in N4, 21.5) | A6 · A6, P5 | M (about 2,500) |
| **Z** N4's acceptance | Section 10 whole in one run; "many things changing at once"; every item of section 15 on the whole `year`, with perf.md 5's report; the three languages and the narrow widths on every view; the data and page service's memory (below); what the page's build weighs; **a list, row by row, of what was exercised for real, what from generated rows, and what waits for which slice** (21.5). Then README 9.2's N4 row is checked off. **Z waits for neither N2.5 nor C3** | · every A and P slice, C1, C2 | M |

In Z (decision 151): the data and page service's resident memory on `year` with no page connected, with
one page open and idle for 120 s, and after the scripted session, recorded in the
acceptance report; no threshold, since there is no number yet to set one from.

### 21.5 What is real and what is faked before N2.4 and N3

Until the Codex adapter (N2.4) and Claude's (N3), every agent in N4 is the fake harness: a
real sidecar process, a real file, the real protocol, and a scripted program in place of
the model. **A row drawn from a generated record proves the drawing. It proves nothing of
a write, a delivery or an effect**, and no acceptance here counts it as that.

| | Before N2.4 / N3 | How the page is still built |
|---|---|---|
| **Exercised for real, end to end** | Every state of a delivery for a message, a stop and a close (the page's words, the place in the line, taken back, the notice of what did not get through); a hold at an unconfirmed message (the script `silent`) and a stop that waits for the harness (`late`, decision 137); the agent's line in `starting`, `working`, `idle`, `stopped`, `lost`, `closed` and a close that waits; the output's `prompt`, `message`, `delta`, `turn`, `tool` (with its process), `notice`, `state` rows and the output's notice; a request the script raises with options, its answer, one answer in progress, a request gone with its start; gates; to-dos; merges as records; everything of chat | — |
| **Shown from generated rows; the round trip is N2.5's** | The option sets a real harness offers; a `question`'s form; a `denied` card and its minute (the time limit on a request that holds nothing is N2.4's core change), and that its end releases `team finish` and `intent done`; usage and the turn's diff; a file change's diff in a `tool` row; a real harness's `compacted` and raw frames (the fake states both, in its own shapes); `runs_model` and `runs_version` | The generator writes them in the shapes sidecar.md fixes; the cards and rows are drawn and tested from them. N2.5 (21.3) owns the proof |
| **Not in N4** | W33 "add harness" (the user, 2026-12-13, [runtime.md](runtime.md) section 9) came with L1, exercised through the machine service with scripted programs. W34 the behaviour test comes with N3 | — |
| **Shown; carried out by a later slice** | That an agent's harness cannot be used (the quota message, an expired sign-in's fact and a used-up quota's, and their rows in "needs you"), the restart message, the reminders: N2.6; recognizing an expired sign-in is the Codex adapter's (N2.4). Processes, leftovers and "end processes": real once N2.3 is merged, and A4 and P5 merge after it | Each of those slices has the page's check in its own acceptance |
| **Not on one computer** | A second machine: "cut off since", a machine cut off under "needs you", "not delivered: desk-mini cut off", "not arrived yet", a machine's card for another machine | The generator writes a second machine's rows; drawn from them, and a page test runs a second machine service, cuts it and brings it back with the data service's clock held by the test. Behaviour is [services.md](services.md) 11.3's steps 5 to 8 |

### 21.6 The client's slices

The user chose the browser alone at cutover, and on 2026-12-30 brought the client's window and
its terminal (C1, C2) forward to before it: running a command must not need another terminal
program. Both are built, in `frontend/desktop/` ([client.md](client.md)). C3 is not.

| # | Builds | Written from · merges after | Size |
|---|---|---|---|
| **C1** The window | The Tauri 2 application: the `page` view on the page service's URL from the client's settings, which shows the page's sign-in form as a browser does; the settings, where the URL is set, reached by the client's menu while the page is open; its own text when the page service cannot be reached: in its own bottom bar while the page is loaded, which it neither replaces nor loads again, and in the settings when the page did not load, loading it when the URL answers (client.md 2); a second start brings the window forward (the framework's single-instance plugin); closing stops nothing. It runs no workriver command (client.md 1, 3). **Its first commit tries the terminal's pane as a second view in the window** (decision 146: a separate window only if that fails) | A1 · A1 | M |
| **C2** The terminal | The bundled terminal view (xterm.js) in the `terminal` view, the pty in the client's process, the docked pane of decision 146 (its bar and button, open, collapse, height); client.md section 4's checks, **on the packaged macOS application** | C1 · C1 | S to M (about 900) |
| **C3** Packaging | The two packages of decision 143; how they are cut is OPEN 11. Unsigned, with the place for signing and notarization left (decision 152); macOS (decision 153) | · the cutover's executable. Not a part of Z | S |

**Tried early, and no slice**: a pty's bytes and its resize in a Rust test, with no
window. It decides nothing of C2's acceptance (decision 139 puts the terminal with N4's
page).

### 21.7 Acceptance

A slice is accepted when its tests are in the suite and green on what is merged (rule 3),
and its measured items are attached with their numbers. A test marked `test.fixme` or
ignored does not count as part of the suite. With each route come the inventory's cases
for its rows (allowed; refused for every other principal; refused outside its state) and
rule 1's test of its response. Every user action of section 10 has one [e2e] test, in the
slice that puts it on the page.

**Z**: the report of perf.md 5 for every item of the table below, both tiers, on the whole
`year`; section 10 whole in one run; no string outside the dictionaries, and the three
languages in step; the list of 21.5, filled; **idle CPU in WebKit at most 1 % of one core
on every view, or N4 is not done** (decision 148); the data and page service's memory with
and without a page, recorded, with no threshold (decision 151).

**C2**: client.md's checks of the terminal, on the packaged application. **C3**: on a clean
account, the core alone runs the services and a browser opens the page; the client
installs after it and opens the same page at the URL set; each upgrades alone.

**The measured items: budget, load, and the first slice that holds each.** Tiers are
perf.md's, aim / blocking at p95. A slice holds an item only on the whole view the item
names; a number taken earlier is reported and decides nothing.

| Item | Budget | On | First held in |
|---|---|---|---|
| 1 Click, typing, completion, expand | 100 / 200 ms | `year`; typing and completion in the input box | P2b; again in every later slice |
| 2 Switch to an intent, the large one too | 200 / 500 ms | `year`, both intents: the flow, the channel's last screen, the counts | P2b |
| 3 Open the long channel | 200 / 500 ms | The 60,000-message channel | P2a |
| 4 Open the long thread | 200 / 500 ms | The 800-reply thread | P2b |
| 5 A task's detail | 200 / 500 ms | A task with a long delivery note: a click on its node to a usable panel with the output link (5.1a) | P2b |
| 6 Own message drawn | 100 / 200 ms | `year` | P2b |
| 7 "Not delivered" to "in progress" | 100 / 300 ms | `year`, a fake agent | P2b |
| 9 Someone's message shown | 300 ms / 1 s | `year` | P2b |
| 11 Paging up 50 | 300 ms / 1 s | The 60,000-message channel | P2a |
| 12 Scrolling 10 s | no dropped frame / 30 fps, none over 100 ms | Each list on its longest | P1 (left), P2a (channel), P3 (graph), P5 (output) |
| 13 First open | 2.5 / 5 s | `year`, cold, signed in: the left column, the flow and the conversation | P2b; again in Z |
| 14 Output produced to shown | 500 ms / 2 s | A fake agent writing | P5 |
| 15 A task's change to its node | 300 ms / 1 s | A scripted agent's delivery; the requests each change makes counted and reported | P3's script; held once a scripted agent can post (W22: A2, P2b) |
| 16 The large intent's first layout | 1 / 1.5 s | 1,500 nodes, from the data to the picture, each browser | P3 (P0 gives the worker's part) |
| 20, the page's half | Items 6, 7 and 9 hold their blocking tier | **200 messages a second on one machine for 60 s** | Z |
| "Many things changing at once" | Items 1, 2, 3 and 12 hold their blocking tier | **60 intents, 20 changes a second, 60 s** (not item 20's load) | Z |
| Idle CPU (decision 148), **blocking** | At most 1 % of one core | WebKit; nothing in progress on screen, 120 s, the last 10 s | Every page slice on its view; Z on all; C1 in the window |

For the one-machine timings and the manager's sampling decisions see
[perf.md](perf.md) section 5. The approval interval starts when the
pending card first appears and ends when its accept button can be
pressed. A read of the request on a machine without a browser ends
earlier and is recorded separately.

### 21.8 The order, and what can be built at once

Rule 3 as a table: what each slice waits for to **merge**. Writing may begin at "written
from" (21.3, 21.4, 21.6), on the other's branch; that is the implementer's risk and no
acceptance.

| Step | Merges | Because |
|---|---|---|
| Now | **A0**; **P0** | A0 shares no file with N2.3 and one interface (21.3): the second of the two to merge adapts. P0 needs no service |
| After A0 | **A1** (its first commit by itself, at once) | — |
| After A1 | **A5a**; **A6**; **A3a**; **A8** (also after N2.3); **P1**; **C1** | They share no file after A1's first commit: `projects/` and `work/` for A6, the chat crate for A3a. C1 needs the real sign-in |
| After P1 | **P2a** (also A3a); **P3** (also A8); **C2** (after C1) | P3 does not wait for the conversation: what needs both is P2b's |
| After N2.3, A8 | **A2** | `node.rs`, `agents/`; the process and sweep interfaces are N2.3's |
| After A2 | **A5b**; **A3b** (also A6: both edit `work/`'s reads) | Files ride in the post; needs and counts read approvals. A3b merges without approvals: whichever of A2 and A3b merges second adds approvals to `needs`, to the counts, and the receipt rows of section 9's function, with their tests |
| After A3b | **A4**; **P2b** (also A5b, P2a, P3) | A4 and A3b both add to `views/` and `delivery/`'s reads |
| After P2b | **P6** (also A4); **P4** (also A5a) | One `chat/` folder and one input box: after its maker |
| After A4 | **P5**, then **P7** (also A6) | P7 shows the manager with P5's parts |
| Last | **Z**. Apart: **N2.5** (after N2.4, A2, A4, P6); **C3** (at the cutover) | — |

**Several implementers.** At most this runs side by side: one on the Rust chain (A0, A1,
then A6 and A3a, A2, A3b, A4), a second on what hangs off it (A5a, A8, A5b), one or two
on the page (P1, then P2a and P3 side by side, P2b, then P4, P6 and P5 side by side, P7),
one on the client (C1, C2). The Rust chain is the long pole.

**The other segments.** What is known of their files is what is on their branches today;
what is not built yet is a guess, and the list is taken again before each slice.

- **N2.3** (close and sweep; a branch exists): `workriver-sidecar/src/testing.rs`,
  `crates/workriver/src/node.rs`, `workriver-sidecar/src/file.rs`,
  `tests/process.rs`, `tests/node/daemon.rs`, `agents/sidecars/mod.rs`. Not
  `agents/mod.rs` and not `agents/consumer.rs`. So A8, A2 and A4 merge after it; A0 and
  A1 do not wait.
- **N2.4** (Codex): the adapter, **and** the sidecar's core, the fake and the contract's
  cases in its first step. **N2.6**: quota and the restart message in the data service. **N3**:
  detection and the behaviour test. None has a branch to compare. Expected to meet A2 and
  A4 in `agents/` and the fake harness; whichever of two is second starts after the first
  is merged.

### 21.9 Decided here by the existing rules, and open for the user

**Decided, with the rule that decides it:**

1. The new page beside the old one in one package until the cutover (21.4): "no two
   mechanisms" is about the running system, and `next` already holds the new modules
   beside the old binary the same way.
2. No mock mode in the page; the demo is a profile of the generator: decision 141.
3. `inputs` and the output reads are built here: the page is their first user and none of
   it is a harness's (code.md 4.1 rule 5). N2.5 stays, as the acceptance nothing here can
   pass.
4. A refusal carries a code, and the dictionaries its text, with the service's sentence
   when they have none: sections 11 and 12 ("a reason by its code").
5. Unread messages are in their index's order: by conversation, and by `pos` inside one;
   "needs you" shows them so, in one list over every place (the user, 2026-12-09).
6. The client runs no workriver command and reads nothing of the data directory: it is a
   window on the page service's URL ([services.md](services.md) U20; [client.md](client.md)).
7. The page has no call into the client, and the terminal's shell gets nothing of
   workriver's in its environment: decisions 142 and 139 ("a plain login shell").
8. Closing the client stops neither a service nor an agent: it is a window.
9. **That a message is begun and unconfirmed is a fact and is always shown**, from the
   first second, on the message ("in progress · N") and on the agent's line ("held at
   an unconfirmed message for N; n wait behind it"), in ordinary ink: decision 137.
   The orange hint past 30 s is decision 149, and apart from it.
10. One command is added to the client for the pane's size ([client.md](client.md) 4),
    since a view cannot size itself and the page may have no channel.
11. A browser or the client on another computer comes in through an ssh forward the user
    makes ([services.md](services.md) 12). Whether more is wanted is OPEN 9.

**Answered by the user** (README 3.4): the terminal's place (146), the URL library (147),
idle CPU as a blocking acceptance (148), the "may be stuck" hint (149), a command only the
user can run (150), the service's memory (151), the client unsigned (152) and for macOS
only (153).

**What decision 150 asks of whom** (a gate, and no new kind):

- **The page**: "copy" on every code block (P2b, in `content/Markdown`); the gate's card
  as section 8.2 has it (P6). Nothing new in the service: the gate is the existing one,
  it is under "needs you", and what depends on it waits.
- **The agents' guide**: the manager kept decision 150 in `workriver guide plan`.
  For a command only the user can run, the agent opens a gate with the command in a
  code block with full paths. Naming the user in a message does not open a gate.
- **Not confirmed in detail** (the manager's reading): that the gate's text carries the
  command, and that the user decides the gate after running it.

**OPEN, for the user** (the recommendation first; 1 to 8 and 10 are answered).

9. **从另一台电脑的浏览器看页面，只支持 ssh 端口转发吗？** 推荐：是。页面服务只监听常开机器的本机地址；另一台电脑先 `ssh -L`
   转发端口，再用账号和密码登录。不做局域网或公网直接访问（那需要 HTTPS，N4 不做）。
11. **两个 brew 包怎么分？**（manager 的理解，未确认细节。）推荐：核心做成 formula，客户端做成 cask 并依赖核心，都放在 workriver 自己的 tap
    里；名字到打包时再定。
