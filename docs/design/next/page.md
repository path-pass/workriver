# next, revision 3.5: N4 in detail — the page

**Status: third draft, on the settled delivery ([delivery.md](delivery.md)) and the user's
inputs of 2026-12-02. A design for confirmation. No implementation.** The main document is
[README.md](README.md). This file makes the page of N4 concrete: where every user action
lives, what the user sees of everything sent to an agent, the cards, an agent's line and its
output, the machines, "needs you", the names the page and the agents share, what the page
asks of the local API, how the page meets [perf.md](perf.md), and what N4 does not do.
**Section 21 is N4's plan**: the slices in order, the local API by slice, what is real
before the real harnesses, the acceptance; the desktop client is [client.md](client.md).
Where the user's decisions changed another file, this branch changed it too, and section
20 lists those files; what the page needs of another file and has not changed there is a
requirement of section 19. Where the files leave the page's behaviour open, it proposes,
and marks the proposal **PROPOSED n**; the list is at the end of the hand-over note
(section 20), one line each for the user to answer yes or no.

Inputs, in order of precedence where they disagree: the user's decisions (README 3.4,
decision 101 and the user's inputs below) > the fixed files ([delivery.md](delivery.md),
[inputs.md](inputs.md), [chat.md](chat.md) sections 1 to 8,
[permissions.md](permissions.md), [data.md](data.md)) > [sidecar.md](sidecar.md) and
[runtime.md](runtime.md) > README section 8 (direction) > this file.

Screens to look at: [page-mock/index.html](page-mock/index.html), a static picture of the
design (plain HTML and CSS, no script, made-up data, Chinese UI text, light and dark). It
draws the user's answers to PROPOSED 1 to 20 (21 and 22, answered later, are not drawn);
nothing else in it is decided by being drawn.

Marks: **[one-way]** a choice later work builds on and could not undo without changing a
contract (section 17 collects them); **[two-way]** a name, a number, a placement;
**PROPOSED n** a choice of this file the user has not confirmed (section 20).

## 0. What changed from the second draft

Fixed by the user, and drawn so:

1. **Three columns** (decision 101 and its correction): left, projects and intents; middle,
   the work: flow, code, machines; right, the conversation. One thing in one place.
2. **An intent's flow is one big DAG drawn top to bottom**, not a column per line. Lines
   exist inside; where one must be told apart it shows on the node as its branch name,
   never as "line N" and never as a colour (section 5.1). The second draft's question 6 is gone.
3. **Every id an agent writes is drawn on the page as a name that can be clicked**:
   each task node shows its name; a task's id in a message is drawn as a chip with the
   task's name and title that jumps to the node (section 3.4). The form `i14#5` is
   decision 128; agents themselves see and write full ids only (decision 133).
4. **Delivery as [delivery.md](delivery.md) settles it** (decisions 102 to 126): the five
   words and "taken back" beside a thing the user sent; a waiting message shows its place
   and how long it waits, and how many times it came back when that is not zero; "take
   back" on a waiting message only; **no resend anywhere**; an agent's hold reason when a
   delivery waits for a newer sidecar; "held at an unconfirmed message" on the agent's line
   (sections 7.1, 9).
5. **"Needs you" has three kinds**: a gate, an approval (a denied card for its 1 minute), an
   unread message that @s the user. A thing the user sent that did not get through is told
   by a system message that @s the user, so it is the third kind and no kind of its own
   (section 7.2). The second draft's group "problems only you can resolve" and its question
   7 are gone.
6. **Several messages in a row**: each shows at once with its state; they are handled one
   per turn, in order, like a chat (section 7.1).

7. **Adding to a message by clicking the place** (the user, 2026-12-02: «能不能做成默认没有chip，
   点击对应的地方追加», then «文件引用太复杂了 代码比如说选中之后可以直接贴到对话里这样？»): the input
   box starts empty and nothing is added from what is on screen. A task node's "add to
   message" was dropped later (item 22): a task is named by "#" or by typing `i14#9`.
   Lines picked in the code view are pasted as plain Markdown text: no file reference, no
   new stored form (section 7.1).

Added after the third draft (the user, on its mock):

8. **The left column in two levels** (section 4): first the projects; a click enters one
   and shows that project's intents, with "← 所有项目" to go back.
9. **The code view's "add to message" is a floating button** shown next to the picked
   lines only while lines are picked (section 5.2); the fixed "selected …" bar is gone.
10. **The needs-you number has one meaning and one look** (section 4): only how many things
    wait for the user in a scope, on the left's rows and beside "← 所有项目" as "其他项目 N";
    none on the right column's label, no breakdown on hover; every other count in words.
11. **An intent's machine is plainly shown** (section 4): in its own place on the row, with
    a machine mark, and in the middle's title with its state and a link.
12. **The left column's footer** (section 4): one row, "机器" (its trouble said in words)
    and "设置"; "＋" for a project moved to the head of the project list.
13. **No row fills, and the project is level two's head** (section 4): neither "needs
    you" nor "picked" fills a row; picked is a thin neutral bar and a semibold title. At
    level two the project is the column's head (back, name, manager, its menu and
    "项目页"), the intents the list under it.
14. **To-dos are the roadmap** (decisions 129 to 131, section 6.1): the project's ordered
    list of what has not started, each with "start"; the left lists every intent that has
    started, drafts included, with its size; an intent has no kind; a spike line is shown
    as one and never merged.
15. **A to-do is archived, not dropped** (decision 132): "归档" in its row's menu, with no
    question; archived ones under the list, folded, and restorable (decision 135).
16. **Agents use full ids only; `i14#5` is the page's drawing of an id** (decision 133,
    replacing PROPOSED 9; section 3.4): the page draws ids, bare or as references, as
    chips, and turns names the user types into ids at sending.
17. **Lines have no colour** (the user's answer to PROPOSED 10, section 5.1): a node says
    its line by its branch; one line is seen by clicking its entry in the key (its nodes
    framed in ink, the rest dimmed); the key folds to "▸ 8 条线" and is remembered.
18. **Answers to PROPOSED 11, 12 and 13** (the user, 2026-12-02): the waiting list as
    proposed; an agent's or the system's message to an agent shows its state only while
    not ended or after a failure (7.1); the stop's sentence is a hint shown only while
    something waits (5.3).
19. **PROPOSED 14 and 18 answered; decision 134** (6.1, 8.1): a to-do's start posts a
    record card in the project channel, whoever starts it; the page picks the draft only
    when the user started it.
20. **PROPOSED 20 answered** (3.4, 5.3): the conversation draws ids as names; an agent's
    output shows full ids as text and draws no chip at all.
21. **PROPOSED 4 answered; every proposal of section 20 answered but 21** (1, 6.1): the
    project's middle is merges | to-dos | manager and opens on the to-dos.
22. **No "add to message" on a node or a thread's head** (5.1, 7.1; the user, 2026-12-02:
    «按你的提议吧»): picking a node opens its thread, so the button fought with the pick. A
    task is named by "#" and its completion, or by typing `i14#9`. The code view keeps its
    floating "add to message / copy" on picked lines and the file row's entry.
23. **The design review of the third draft, applied** (the manager's decisions on its
    findings): a reference is one line with no details and may carry the one direct action
    on its thing (3.2); picked and focused are drawn with the ink mark everywhere, and
    violet marks where the user acts (the user, 2026-12-03; 2, 4, 5.1, 5.2, 13); a
    machine offline is orange everywhere (4); decision 127 places the notice of a failed
    answer, stop or close (7.1); size in a new intent's form and its edit (4).
24. **PROPOSED 21, 22 and 23 answered** (the user, 2026-12-03): an id in a message's prose
    is drawn as its name, an id inside code is shown as written with a hover hint that
    names it (3.4); the recipient is chosen in one place, the chip before the box, and an
    agent named in the text is a reference that prompts nobody (7.1); no column marks a
    spike (README 5.3). Nothing in section 20 is open.

Kept: everything the review of the first draft settled (the closed worker that nobody
starts again, the read position, the operations' states read with their objects, the
merges' order, this machine's observations only, the requirements for the API slice).

The second draft's remaining questions 1 to 5, 8 and 9 were PROPOSED 1 to 7, unchanged
in substance; decision 128 (2026-12-02) answered PROPOSED 1, 2, 3 and 5.

## 1. In one page

- **Three columns** (decision 101). Left, in two levels: the projects, or one project's
  intents (section 4); "machines" at its bottom. Middle:
  the work of what is picked on the left, or the machines. Right: the conversation of what
  is picked (and "needs you", decision 128).
- **An intent** picked: the middle shows its **flow** (all its tasks as one DAG, top to
  bottom), its **code** (one line's change against its base, decision 128) or its **agents**
  (their lines and one agent's output, decision 128); the right shows its channel.
- **A project** picked: the middle shows what belongs to the project and is listed nowhere
  else: its merge requests, its to-dos, its manager (the user, 2026-12-02: «提议 4： 行»),
  opening on the to-dos; the right shows the project channel.
- **"Machines"** picked on the left: the middle shows the machines (section 6.2); the right
  keeps the conversation that was open.
- **A click on a task** in the flow opens the task's thread in the right column (decision
  128); the thread's head holds the task's facts.
- **Names**: the page draws a task's id as one name, `i14#5` (decision 128), on its node,
  in its thread's head, and as a chip wherever a message holds its id; a chip jumps to the
  node. Agents see and write the full ids (decision 133).
- **Everything the user says is a message**, to at most one recipient. Everything the user
  sends (a message, an approval's answer, a stop, a close) is a delivery and shows one of
  the five words, always the same, beside the thing itself; a gate answer and a sweep show
  their receipt in the same words ([inputs.md](inputs.md) section 1.2).
- **Cards** are system messages drawn as cards, in the conversation: a gate, an approval, a
  model's question, a denial with "approve one retry", a task's delivery, a finding, a
  handoff, and the notice that something did not get through.
- **The look is today's** (section 18): the dark left column, the river colours, the
  system font, the sizes and radii of [presentation.md](../ui/presentation.md).

## 2. The present page: kept, changed, dropped

The present page is `frontend/web` ([DESIGN.md](../../../DESIGN.md), `docs/design/ui/`).
[code.md](code.md) section 4.4 gives N4's folders: `app/`, `api/`, `projects/`,
`intents/`, `chat/`, `agents/`, `code/`, `attachments/`, `machines/`, `session/`,
`content/`, `ui/`, `i18n/`.

| Present | In N4 | Why |
|---|---|---|
| `index.css` tokens, `theme.ts` (system, light, dark), the colour roles, type, space and shape of `presentation.md` | **Kept** (section 18). **Two roles change meaning.** Orange (`--hold`, "an agent waits in its terminal") becomes "look at this: it cannot be confirmed, cannot complete or cannot be reached" (a machine offline is orange everywhere, section 4). Violet (`--you`, "waiting for you, and what you picked") changes only in "picked": **violet marks where you act**: what waits for you, and the primary action (the primary button, a switch's picked choice, a link). What is picked (a row, a node's ring, a file, picked lines) and the focus ring take the ink mark (`--ink`; on the dark left column its own ink), section 4. `presentation.md` changes with N4 (section 19, item 13) | No terminal; colour means state, violet where you act (the user, 2026-12-03) |
| `ui/primitives/` (shadcn on Radix), `ui/Icon`, `ui/Tip`, `ui/CopyButton`, `ui/DraftField` | **Kept** | Material |
| `content/` (Markdown, Prose, Chips, the Mermaid diagram) | **Kept**; Mermaid loaded only when a message has a diagram. **A bare URL's end** (decision 136) is the earlier of the present CJK boundary rule and a library's answer, with no URL pattern of our own (21.4) | Messages are Markdown |
| `attachments/` (Thumbs, Viewer) | **Kept**, reading through R16 | A file belongs to its message |
| `i18n/` with English, Chinese, Japanese | **Kept**, all three in step (CLAUDE.md) | Rule |
| `lib/` (`useResize`, `storage`, `text-drafts`) | **Kept** | Column widths; drafts survive a reload |
| `session/` (sign-in) | **Kept** | Signing in is not a row (permissions.md rule 10) |
| `api/http.ts`, the page-load performance log | **Kept and re-pointed** to the new calls (perf.md section 5) | The mechanism stays |
| `code/` (CodeLayer: the file tree beside the diff, "only show changed", the filter; FileDiff with diff2html) | **Kept as the middle's code view** (section 5.2), fed by R17 per line; the whole repository's tree (the switch "only show changed" off) is not in N4 | The user asked for code in the middle; R17 gives a diff, not a tree |
| `conversations/Turns.tsx` (bubbles, the status line under a message), the input box | **Changed** into `chat/`: the right column's conversation, windowed with `react-virtuoso` (chat.md section 9), the @ picker in the existing `popover`; the status line draws a delivery's state (section 9) | One mechanism for all conversation |
| `content/Chips` | **Kept and widened**: a task's chip (its name and title) and an agent's chip, drawn from a reference in a message | Section 3.4 |
| `work/` (nodes, layout, findings, the gate's form, evidence) | **Changed** into `intents/`: one DAG drawn top to bottom, laid out by `@antv/layout`'s dagre as today; the line on the node; the task's facts head its thread | Decision 101; the user's input on the flow |
| `planning/Rail.tsx` | **Changed** into `projects/` (the left column): two levels, the projects, then one project's intents with a way back; "machines" at the bottom; the intents' actions on their rows | No workspace, no unit; the user's input on the third draft |
| `attention/` (Needs you, the sound) | **Changed** (section 7.4); the sound kept as today (section 18) | New sources |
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
| Middle | What the left has picked: an intent's flow, code or agents (section 5); a project's merges, to-dos and manager (section 6.1); the machines (section 6.2) | The rest |
| Right | The conversation of the project or intent picked (section 7.1); and "needs you" as a second choice on top, with no number on its label (decision 128; the user, 2026-12-02) | 340 to 640 px, 420 by default, dragged and remembered |

The middle's switch is remembered per browser, not per intent: switching intents keeps
"code" if "code" was on. Picking "machines" on the left leaves the right column on the
conversation it had.

### 3.2 One thing, one place

The rule of decision 101, made checkable: **a thing's whole content is in one place;
anywhere else it appears only as a reference: one line that links to that place** (its
name or number as a chip, a node, a row of a list, one line of a notice). **A reference
has no details, and may carry the one direct action on that thing**, no other: a row of
"needs you" carries a gate's answer, an approval's answer or a message's "mark read"; a
manager's or a teamlead's line where it is referred to carries "start again" when its
state calls for it (W6, W13); a machine's card carries a project's approval mode there
(W4). A reference says the thing's state in words when the thing is an agent or an intent
(its line's state, section 5.3's table, or README 5.2's), since that is what the line is
for. A list whose rows refer to things is a place of its own when it shows something no
one of those things holds: the agent's waiting list (5.3) is **the place of the order of
what waits for that agent**, and its rows show that order's facts (place, wait, times it
came back, hold reason) beside the reference.

| Thing | Its one place | References elsewhere |
|---|---|---|
| A project, an intent: name, number, state, machine, its actions | Its row on the left | The middle's and right's titles name it in one line; the middle's title also says the intent's machine and its state |
| An intent's goal and delegation note | The top of its flow | — |
| A task: its facts (name, kind, line, state, agent, dependencies, started with and ran, evidence) | The head of its thread (right) | Its node in the flow; its chip in a message |
| A task's delivery note, findings, gate, approvals | Their cards in the task's thread (right) | A node's marks; a row of "needs you" |
| A line: repository, branch, state, merge requests and their results | Its entry in the flow's line key (middle, section 5.1) | Its branch on each of its nodes; the code view's line picker names it |
| A project's merge requests across its intents | The project's merges (middle) | A line's result in the line key; the request's notice in the channel (one line, a link) |
| An agent: its line (state, actions), its processes, its output | The agents view of its intent, or the project's manager view (middle) | Its name as a chip wherever it appears; a manager's line on its project's row and level two's head (section 4) and a teamlead's on its intent's row, each with "start again" as its one action |
| A message, and the state of its delivery | Its place in a channel or a thread (right) | A row of "needs you" (first line, "mark read"); a row of the agent's waiting list (first line, "take back" on the user's own waiting message) |
| The order of what waits for an agent | The agent's waiting list, at the top of its output (section 5.3) | "3 waiting" on the agent's line, which opens it |
| A machine | Its card in the machines (middle) | Its name on an intent's row |

### 3.3 Addresses **[one-way]**

An address names objects by id, so a link survives a supersede (the new intent has a new
id) and names exactly what was looked at. Display numbers are only shown.

| Address | Shows |
|---|---|
| `/` | The last place the user was on, else level one of the left column and "pick a project" |
| `/p/<project id>` | A project: middle as last used, right its channel |
| `/p/<project id>/i/<intent id>` | An intent |
| `…?view=flow\|code\|agents` | The middle's choice |
| `…?task=<task id>` | The flow with that task's node picked and its thread open (where a task's chip leads) |
| `…?agent=<agent id>` | The middle's agents view with that agent's output |
| `…?thread=<message id>` | The right column on that thread |
| `…#m-<message id>` | The conversation at that message (needs the anchored read of section 14.1) |
| `…?right=needs` | The right column on "needs you" (decision 128) |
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
| A task | Its id; in a message, `<#task:ID>` (chat.md section 2) or the bare id | **`i14#5`** (decision 128): the intent's display number, `#`, the task's number in that intent, counted from 1 (decision 81), and its title, as a chip `i14#5 冲突提示`; its node; its thread's head | The intent's flow, the node picked, its thread open (`?task=`) |
| An agent | Its id; in a message, `<@agent:ID>` or the bare id | Its name, `worker-3`, with its mark, as a chip | The agent's line and output (decision 128) |
| A line | Its branch | Its branch, `feat/offline-ui` (a line with no repository, its title); never "line N" | The flow with that line's nodes marked |
| A commit | Its hash | Its short hash, in mono | The code view at that commit |

**(a) Drawing an id.** In a message's text the page draws as a chip every reference of
chat.md section 2 and **every bare full id** of a task, an intent or an agent that an agent
wrote without the reference form. A chip names what the id names, for ever: an earlier
attempt's task keeps its own name with "以前的尝试" after it (decision 81), since the id
does not move when an intent is superseded. **An id that is not in this copy, or that the
reader may not read, is drawn as "不在这里"** (the id's first 8 characters in mono, quiet,
no title, no link): an id carries no right, and its name and title come only through the
reader's scope, the one `access` builds for the reader ([permissions.md](permissions.md)
rules 3 and 4; chat.md section 5).

**One rule for code** (the user, 2026-12-03, answering PROPOSED 21: «行，按你的»): **an id in
a message's prose is drawn as its name; an id inside code (a fenced block or inline
backticks) is shown as written**, as the full id, text that copies as it is. Inside code
the full id has a **hover hint** (and the same on keyboard focus) that says what it is:
the task's, intent's or agent's name and title (`i14#5 冲突提示`), or "不在这里" when it is
not in this copy or the reader may not read it. The hint takes nothing from the copy and
adds no link.

**One rule: the conversation draws ids as names; the output is the record** (the user,
2026-12-02, answering PROPOSED 20: «agent视图保持原样吧， 对话里的长id才自动转换 怎么样»). Only the
conversation, its messages in channels and threads and its cards, draws a full id as its
chip. An agent's output view draws none (below).

**(b) Typing a name.** When the user types `i14#5` or `i14` in the input box, or picks one
from the completion "#" opens, the page shows it as the chip it resolves to in the
project, and **turns it into the full id at sending**: a task into `<#task:ID>`, an agent
named in the text (by "@" or by its name, 7.1: a reference, never the recipient) into
`<@agent:ID>`, an intent into its bare id (chat.md section 2 has no
intent reference; the page draws the bare id back as `i14`). A name the page cannot
resolve (no such intent or task in this project now) **stays text**, and the box says so
before sending, under the text: "i99 不是这个项目里的 intent，会按原文发送". The user's own
text is sent as written otherwise. **So when the user types `i14#9`, the agent receives
the task's full id and never sees the name** (the user's question, answered by decision
133): the name is the page's drawing only, and nothing that reaches an agent carries it.

**All of this is a lookup on the page machine** (decision 133): ids to names for a page of
messages, names to ids for the input box. **Nothing in the daemon's logic, in chat's
`post` or `form`, or in the command line changes**, and no agent's prompt carries a name.

- **The reads**: the chat read's answer carries, for its page of messages, one map of
  every id found in their texts (references and bare full ids, those inside code too, for
  their hover hint) to its kind, its page
  name, its title and its attempt, or "not here" (section 14.1). The service finds the
  ids by one scan of the page's texts and resolves them with one batched named read per
  kind; **there is no request per id**. Typed names are resolved by one read for the
  names in the box at sending (`GET /api/names`), and the completion by the same read as
  the user types. Section 19, item 8.
- **An agent's output** (section 5.3) shows everything as the agent wrote and ran it:
  full ids stay as they are, as text, **with no chip anywhere in it**: not in a command,
  its arguments or its output, and not in the agent's own text or its thinking. The output
  read therefore carries no map of names.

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
- **A click on a project enters it** (level two) and picks it: the middle shows the
  project (section 6.1), the right its channel (the user, 2026-12-02).
- **The list's head**: "项目" and, at its right end, "＋" (add a project, W1; its tooltip
  and accessible name "添加项目"). Adding a project belongs to the list it adds to, so it is
  only on level one.
- Order: as the projects were added. Archived projects are behind "archived (N)" at the
  end, folded.
- **The footer, on both levels** (the user's input on the mock, 2026-12-02: «这块太丑了»):
  one compact row under a hairline, aligned with the rows above (the same 8 px inset and
  row height), two buttons, each an icon with its label:
  - **"机器"** (the correction to decision 101): it opens the machines in the middle. When
    something is wrong it says what, in words, in orange (`--hold`, the colour of "cannot
    be reached" everywhere, section 2): "机器 · 1 台离线", "机器 · 1 台版本不同", "机器 · 2 台有问题"
    when the kinds differ; when nothing is wrong, the label alone. No unexplained dot.
  - **"设置"** (theme, language, sound), at the row's right end.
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
    13 px) and its menu "⋯" (settings, W2 to W5: title, the manager's and the teamlead's
    default harness and model, ask or auto, repositories, per-machine approval mode,
    archive). Starting the manager again is not in it: it is the manager's action, on the
    line below.
  - Its manager's line (the crown, its line state as on level one; "start again" where
    section 5.3's table offers W6).
  - **"项目页"**, then quietly "频道 · 合并 · 待办 · manager" and "›": the action that picks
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
  orange when the machine is offline (as everywhere, section 2); a draft with no machine says "还没有机器" there. (The user,
  2026-12-02: «intent没显示在哪台机器».) An abandoned intent with agents still to close shows "closing N agents" until N
  is zero.
- **Which intents**: every intent that has started (decision 129): the drafts being
  prepared for delegation and the delegated ones. What has not started is a to-do, in the
  project's roadmap (6.1), never on the left.
- **Order**: by rank. Drag a row, or Alt+↑/↓ on it, to rank (W11). Drafts are in the list.
- **The picked row** (the bar and the semibold title above) opens to two more lines: its teamlead's name (a chip that opens the
  agents view) and its row menu "⋯": edit title, goal, delegation note and size (W9; the
  note is `brief`), the teamlead's harness and model (W10, draft only), delegate to a machine (W12,
  draft only: a select of the registered, active machines), start again (W13), abandon
  (W14, draft or delegated), supersede (W15, draft or delegated), split (W16, delegated),
  mark done (W17). Each is offered only in the state its row allows (section 10); a
  refused one shows the refusal's words in the dialog. Where the state itself calls for
  one (start failed, teamlead closed, stuck with the teamlead stopped, finished with the
  manager), that action is also a button on the row's state line.
- **Ended intents** (done, abandoned) are behind "ended (N)" at the end of the list,
  folded, read in pages.
- **A superseded number is one row**: the present attempt. Its earlier attempts are under
  it when it is picked: "earlier attempt, abandoned", a link (decision 81). A split has its
  own number and row.

**Colour means state; violet marks where you act** (the user, 2026-12-02, asked what the
two fills of the left column meant, then: «这两个颜色都不需要»; and 2026-12-03, to the
manager's recommendation: «先按你推荐吧 反正ui好改»). A colour says a state: a state's dot, a
machine offline (orange). **Violet marks where you act**: what waits for you (the needs-you
number, "waits for you") and the primary action (the primary button, a switch's picked
choice, its underline, a link). **What is picked and what has focus are drawn with the ink
mark**, the text's own ink (`--ink`; on the dark left column, the column's ink), which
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
- **The focus ring** (13): ink. The primary button, a switch's picked choice and a link stay
  violet: they are where the user acts, not what is picked.
- A row takes a quiet fill only under the pointer (hover), never as a lasting mark.

**The needs-you number: one meaning, one look.** The user, 2026-12-02: «现在的UI的数字有点迷惑
看不懂数字的意思», «不需要明细，右边的需要你就不需要数字了；数字的样式不好看».

- A number drawn in the needs-you style means only **how many things wait for the user in
  this scope**: gates waiting, approvals pending, unread messages that @ the user (README
  5.2's three kinds). It is on a project's row (the project and all its intents), an
  intent's row (the intent, its channel and its threads), beside "← 所有项目" ("其他项目",
  all other projects), and on the narrow bar's "projects" (all projects; the user, 2026-12-02).
  Nowhere else: not on the right column's "needs you" label, and no breakdown on hover.
- **Every other count is written with its word** and in the text's own style: "4 条回复",
  "进行中的 intent 5", "已结束 (6)", "关卡 1 条" in "needs you"'s groups.
- **Its look**: a solid pill in the violet of "needs you" (`--you`; on the dark left
  column `--rail-you` with the column's own colour as its text), 18 px high, at least
  18 px wide so one digit is a circle, 11 px semibold tabular figures, centred; at the
  right end of its row's first line, in line with the title. It is never an outline,
  never beside a word that counts something else, and "99+" past 99. (Slack draws a
  mention count as a solid filled pill at the row's right end; this follows it, in
  workriver's violet, since a red here would read as a failure.)

**The intent's machine in the middle**: the middle's title line says where the intent
runs, after its name: "i14 离线同步 · 在 desk-mini" with the machine's state ("在线", or
"离线，自 14:02" in orange), and a click on the machine's name opens the machines at that
machine's card (`/machines/<machine id>`). A draft says "还没有机器" there.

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
  tasks; typing a task's name (`i14#5`) goes to the task.

## 5. The middle: an intent

A switch at the top: **flow | code | agents** (decision 101 names flow and code; "agents"
is decision 128). The middle's title line names the intent in one line (a reference, `i14
离线同步`), says where it runs ("在 desk-mini · 在线", a link to that machine; section 4) and
holds the switch.

### 5.1 Flow: one DAG, top to bottom

The user's input of 2026-12-02: lines may exist inside; on the page an intent's flow is
**one big DAG**, not columns per line; a task shows the name the page draws for its id
everywhere (section 3.4).

- **At the top**: the intent's goal and its delegation note, folded to two lines with
  "more" (their one place).
- **The line key**, under the goal (the user, 2026-12-02, after asking «unit过多颜色不够怎么办»:
  «行»). One entry per line, in the order the lines were made: its branch
  (`feat/offline-ui`; a line with no repository, its title), its repository, its state
  (open, closed, dropped), and its merge requests' results ("merged a91e3b4", "failed",
  "withdrawn", "requested"; each links to the project's merges). It is the one place of a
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
- **A spike** (decision 131): a line whose branch is `spike/…`. Its entry says so in words,
  "实验 · 不合并", in place of merge results; it never has a merge request and never appears
  in the project's merges. When it is closed its entry shows the start of its handoff
  ("学到的："). Its nodes are drawn as any line's. A line's kind is its branch prefix and
  nothing else: `feat/`, `fix/`, `chore/`, `spike/`; an intent has no kind.
- **The product's refusals are shown as it gives them.** `line add` and `line edit` (a
  branch that is its base, or one without `feat/`, `fix/`, `chore/` or `spike/` and a
  name) and `merge request` on a spike are the teamlead's commands, refused with the
  sentences of README section 5.3 and 5.6. The page does not rephrase them: where they
  appear (the command's result in the teamlead's output, 5.3) they are the product's own
  words, from the dictionaries.
- **Counts by state** in one line ("2 doing · 1 gate waiting · 5 delivered"), from the
  intent read itself (section 14.1), not from the paged tasks.
- **The graph**: every task of the intent is a node, every dependency an edge, laid out
  top to bottom by `@antv/layout`'s dagre (as today, with the direction turned): a task
  that depends on nothing is at the top, and a task is below everything it comes after.
  Lines play no part in the layout: a dependency across lines is an edge like any other.
  The graph is wider than the column when many tasks run side by side; it scrolls both
  ways, and the minimap of React Flow shows where one is.
- **A node** keeps today's shapes and state colours: square corners for implementing, a
  pill for a review, a double frame for a gate; water for done, amber for under way,
  violet for waiting for the user, neutral for not started, a dropped task as today.
  On it: **its name `i14#5`** in mono, its title (two lines at most), and **its line**: the
  branch under the title, quiet, cut from the left when long (`…/offline-ui`). A task with
  no line says nothing there. The agent's mark on a node with an agent; a blind review says
  "blind". Nothing else: the rest of a task is in its thread's head.
- **A click on a node** picks it (a 2 px ink ring on its border, section 4) and opens its thread in the right
  column (decision 128). **A node has no "add to message"**, and neither has a thread's
  head (the user, 2026-12-02: «按你的提议吧»): picking the node already opens its thread, so a
  button beside it would fight with the pick, and it would not say where it adds. To name a
  task in a message the user types "#" and picks it from the completion, or types `i14#9`,
  which the page recognises (section 3.4, decision 133). The node and the thread stay in step: picking another node moves
  the thread. A task's chip anywhere does the same, and scrolls the node into view.
- The large intent (120 lines, 1,500 tasks): the title line, the line key and the counts
  are drawn first and take a click; the layout runs off the main thread, with a quiet
  placeholder where the graph will be, and React Flow draws only the nodes in view
  (perf.md items 2 and 16, section 15).

### 5.2 Code (decision 128)

The present code view, reused for a line:

- **A line picker** at the top: the intent's lines that name a repository, each by its
  branch and repository ("feat/offline-ui · app"). A line with no
  repository is not in the picker; an intent with none says "no line of this intent
  produces code".
- **What is shown**: the line's change against its base (`base...head`, as today's unit
  change), or one commit of the line (a commit picker: "the whole line" or each commit,
  newest first). The file tree of changed files on the left ("only show changed" always
  on: the whole repository's tree is not readable in N4), the diff on the right, as
  today: the tree toggles, is filtered, sticks while the diff scrolls. The picked file is
  drawn with the ink mark (section 4), not in violet as today.
- **Read when shown** (R17), never on a change notice by itself: a "newer commits"
  line appears when the line's head moved, and reads on a click.
- **Picked lines** (a drag over the diff's lines, or Shift+click), framed with the ink
  mark (section 4). The user's input on the
  third draft: «代码的已选中做成只有选中的时候出来的悬浮按钮». There is no fixed bar: **while lines
  are picked, and only then**, a small floating button group stands next to the picked
  lines, at the right end of the last one: "add to message" and "copy". It goes away when
  the pick is cleared (a click elsewhere, Esc) and moves with the lines when the diff
  scrolls. "Add to message" pastes them into the input box of the open conversation (7.1)
  as text and clears the pick. A file's own "add to message", in the file tree's row menu,
  pastes its path alone.
- A manager never reads code (R17); the user does.

### 5.3 Agents (decision 128)

The intent's agents, and one agent's output beside its line.

**The list** (R12), on the left part of the middle: the teamlead first, then the workers by
name; each a line: the agent's mark, its name, its role (teamlead, worker, blind worker),
its state in words, and its actions. On hover or focus: its harness, the model asked and
what it really runs (`runs_model`, `runs_version`; "not reported"), its generation, since
when. "copy id". A click shows its output beside the list.

**The line's state, the first row that holds** (data.md `agent.state`; sidecar.md 2.6,
2.7, 6.1, 6.4):

| # | Situation | The line says | Colour | Actions for the user |
|---|---|---|---|---|
| 1 | A close accepted that cannot complete: the sidecar does not answer (no binding for 45 s while its lock is held) | "closing: it cannot complete: its sidecar does not answer" | orange | "end its processes" (below) |
| 2 | A close accepted that cannot complete: the sidecar is gone and its harness still runs | "closing: it cannot complete: its harness process is still running" | orange | "end its processes" (below) |
| 3 | A close accepted that cannot complete: `starting` found after a daemon restart, past the launch deadline, no child of this daemon | "closing: it cannot complete: it did not come up" | orange | "end its processes" (below) |
| 4 | A close arrived (the fence) and has not taken effect: its delivery `waiting` or `handed`, also while the row already says `closed` | "closing…", with the close's state (section 9); while `starting`: "closing…: it closes as soon as it has started" | amber | none |
| 5 | `closed`, its close `failed` with processes still running | "closed; N processes are still running", with the list (the rule for those with no marker, below) | orange | "end these processes" (below) |
| 6 | `closed` | "closed by you / by its teamlead / by workriver" | neutral | a manager: "start again" (W6, the project open). A teamlead: "start again" (W13) **only while its team is neither `finished` nor `stopped`** (permissions.md W13; the same condition as row 11). A worker: none, and nobody else can either: "it stays closed" |
| 7 | `starting` | "starting" | amber | close |
| 8 | `lost`, no binding for 45 s while its lock is held | "its sidecar does not answer" | orange | close |
| 9 | `lost`, the sidecar gone and its harness still running | "its sidecar is gone; its harness process is still running" | orange | close |
| 10 | `lost` | "not heard from since 14:02" | orange | close |
| 11 | `stopped` | "stopped: <why>" (`start_error`, or the harness's end) | neutral | a manager: "start again" (W6). A teamlead: "start again" (W13) **only while its team is neither `finished` nor `stopped`** (as row 6). A worker: no button; "its teamlead can resume or replace it". close |
| 12 | `waiting_quota` | "waiting for quota until 18:00" / "…, last seen 17:12" | neutral | close |
| 13 | `blocked` | "waiting for you" (an approval or question is open) | violet | stop turn; close |
| 14 | `working` | "working, turn 7" | amber | stop turn; close |
| 15 | `idle` | "idle since 14:02" | neutral | close |

Rows 1 to 3 and 8 and 9 are observations of the runtime of **this machine** only: an agent
on another machine shows rows 10 or 4 (section 16, N5). Under any row, a recovered
generation with leftovers of the run before adds "N processes of its previous run are
still running", counted from the recorded outcome of the sweep before the recovery
(`alive` and `unverifiable`), never from a scan; the live list is read when the agent's
output view opens, and "end these processes" is offered there (below).

**What waits for the agent, under any row** ([delivery.md](delivery.md); read with the
agent, section 14.1). Quiet lines under the state, each shown only when it holds:

| Holds | The line says |
|---|---|
| A message of this agent is `handed` and has no echo (delivery.md section 7: no time ends it), for longer than a threshold of display (21.9, OPEN 4: every ordinary delivery is in this state for a moment) | "held at an unconfirmed message for 6 min; 3 wait behind it", the message a link. Orange. The user's close ends it; a stop of that turn waits ("not delivered", waiting) until the harness answers, and is then carried out (decision 137) |
| Deliveries wait for it | "3 waiting", which opens the waiting list (below) |
| A waiting delivery is one its running sidecar did not state it can carry (decision 122) | "its running sidecar is older: 1 waits for its restart" (a message or a close), or "…: 1 cannot be carried by this run" (an answer or a stop, which ends with this run) |

**The waiting list** (the user, 2026-12-02: «行»), at the top of the agent's output view, folded to its
count: everything that waits for this agent, in the order it will be handed (B6: the order
number, then the arrival number), so the place shown is the real one. **The list is not a
reference: it is the one place of the order of what waits for this agent** (section 3.2).
Each row refers to its thing in one line (its kind: message, answer, stop, close; who sent
it; the first line; a click goes to it in the conversation) and shows that order's facts
beside it: its place ("1st"), how long it has waited, the times it came back when not
zero ("came back 2 times: its agent restarted before writing it"), and its hold reason
when it has one. Its one action is "take back", on a waiting message the user wrote
(decision 111). Starvation is not handled (decision 109): this list and
the message's own place are how it shows.

- **Close while starting** (decision 86): Close is not disabled. A launch that then fails
  settles the close: "closed".
- **Stop turn** asks nothing. It names the turn the line showed (generation and turn). It
  is a delivery (order number 200): it is handed before any waiting message, while that
  turn runs and the harness has named it (decision 137: until then it shows "not
  delivered", waiting, and the agent's line says what it is held at). A stop whose turn had already ended: "not delivered: that turn has ended";
  one written while the turn ended another way: "did not take effect: the turn ended
  another way" (decision 120). After the stop the agent takes the next waiting thing by
  the ordinary rule (decision 110): if the user wrote meanwhile, that message comes next;
  if not, what waited goes on. The stop asks nothing. **Its hint** (the user, 2026-12-02,
  «按你的»): "只停这一轮；等着的消息会接着给它" is not a fixed text beside the button; it is the
  button's hint on hover and on keyboard focus, and **only while something waits for that
  agent** (its waiting list is not empty, 5.3). With nothing waiting the button has no
  hint.
- **Close** asks once. For a manager or a teamlead: "Close it? Its turn is stopped and its
  processes are ended. It stays closed until you start it again." For a worker: "Close
  worker-3? Its turn is stopped and its processes are ended. It stays closed: nobody can
  start it again. Its teamlead can start another worker for the task." (permissions.md
  T17: a worker is resumed only when it is `stopped` with no close accepted.)
- **End its processes** (decision 95, W30). **One rule: a process workriver can name has
  an end button, wherever it is listed.** An agent's processes are listed, and so have the
  button, in three places on its line: rows 1 to 3 ("end its processes"), row 5 ("end these
  processes"), and its previous run's leftovers under any row ("end these processes", in
  the output view where the live list is read). The machine's leftovers (6.2) follow the
  same rule. The button lists the processes the read found (pid, started, command, how
  tied) and asks once; it is a sweep of those that carry a marker. After it on rows 1 to
  3, the agent is `closed` and stays so; row 6 applies.
- **Processes without a readable marker** (sidecar.md 6.1 step 7: after decision 93 the
  ordinary case on macOS, the tool shell): listed with "workriver cannot end this one: end
  it by hand (pid 48230)", and not part of any sweep. The button counts only those it can
  name ("end these 2"); when none carries a marker there is no button, only the sentence.
- **A stop's and a close's state**: they are deliveries (decision 106). The line shows the
  user's own stop or close that has not ended, and the last that ended, each with its
  words (section 9; read with the agent, section 14.1). No "take back" for them (decision
  111). One that did not get through is also told by a notice that @s the user (section
  7.2).
- **A blind worker** is marked "blind" with "made for i14#5"; after its delivery:
  "delivered; kept for questions until its teamlead closes it".

**The output** (R13), beside the list, for the agent picked:

- At its top, above the record and drawn by the page: the agent's task (its chip) or "no task"; the waiting list, folded to its
  count (above); and, read when the view opens and by "read again" (never polled), its
  processes: pid, started, command, how found (marker, second marker) — this machine only.
- Windowed, read from the end in pages (at most 500 rows or 4 MiB, sidecar.md 7), older on
  scrolling up, new rows live while the view is open (the `head` notice; perf.md item 14):

  | Row kind | Drawn as |
  |---|---|
  | `prompt` | "prompt", its text folded to its first lines, and the message it came from (a link) |
  | `message`, `delta` | The agent's text as Markdown, as it wrote it: a full id stays a full id, never a chip (section 3.4: the output is the record); deltas of one item joined into one growing block |
  | `reasoning` | "thinking", folded |
  | `tool` | One block per item: its kind (command, file, MCP, web, other), its title, `started` → `completed` with the exit code; the command and cwd; the output folded to 12 lines with "show all"; a file change's diff by diff2html, or as raw text when it cannot be drawn (the user's decision of 2026-11-29); a running command: "running for 1 min 20 s" |
  | `request`, `settled` | One line: the request's kind and summary, its state, a link to its card in the conversation |
  | `turn` | A divider: "turn 7 started" / "turn 7 ended: finished / interrupted (stopped by you)", the usage when given, and "the turn's diff" when given |
  | `quota` | "quota used up until 18:00" |
  | `notice` | A quiet line; amber where `level` says so |
  | `compacted` | "the harness compacted its context" |
  | `stopped`, `closed`, `launch`, `state` | One quiet line each |
  | `other` | "a frame workriver has no kind for", folded, as text |
  | `frame` | Not drawn |

- "The harness's own frame" on a row (decision 98) reads that row's `raw` and shows it as
  text; a delta row has none (decision 99).

## 6. The middle: a project, and the machines

### 6.1 A project (the user, 2026-12-02: «提议 4： 行»; the to-dos of decision 129)

A switch at the top: **merges | to-dos | manager**. **It opens on the to-dos** (the
manager's addition, answered with the same «行»): a project picked shows its roadmap first,
and the switch keeps no other choice between visits. Nothing here lists the intents.

- **Merges** (R9): the project's merge requests across its repositories, **grouped by
  intent in the intents' rank, and within an intent as its team made them** (the order the
  merges port reads, README 5.6's "not in the order yet"; nothing is queued in this
  version, so every request is in that tail). Within a page, a group's open requests (no
  result, not withdrawn) come first. Each request: repository, its line's branch, the candidate
  commit, the line's review tasks whose `reviewed_sha` is that commit ("no review of this
  commit" when none; "reviews not available" when the line is not in this copy), the
  line's findings by state, what the implementation and each review were started with and
  ran, and its result: "merged <commit> (fast-forward / merge commit / other)", "failed:
  <note>", "withdrawn". **The read never returns `queue_no`, the `merge` row's state or
  `with_turn` to the page** (decision 74). A page of this read costs in proportion to the
  requests of the intents it passes over (the accepted ceiling, perf.md 6, code.md 4.6).
  The user has no merge action (W19 to W21 are not offered).
- **To-dos: the project's roadmap** (decision 129; the user: «原来的backlog没啥用。 合并成待办吧。
  左侧是已经开始了的（包含准备委派） 待办就是原来的roadmap»). What has not started, in order. No
  backlog beside it, no tags (decision 130), no kind (decision 131).
  - **The list** (R21): the project's `open` to-dos in rank order, in pages of 50. Each row:
    its place handle, its title, its size (`S` / `M` / `L`, the same quiet mark as on the
    left), its text folded to two lines with "more", and who added it ("你", or the
    manager's name) and when.
  - **Add** (W18): "＋ 待办" at the list's head: title, a few sentences, size. A manager's
    notes of what is unfinished are rows of this same list (data.md `todo`), marked by
    who added them.
  - **Edit** (W18) in place: title, text, size. **Order** (W18): drag a row, or Alt+↑/↓ on
    it. **Archive** (W18, `todo archive`, decision 132: «不要叫丢弃 叫 archive»): "归档" in
    the row's "⋯". It asks nothing, because nothing is lost: the row leaves the list and
    is kept as `archived`.
  - **Archived to-dos** (the user, 2026-12-02: «行», decision 135): under the list,
    folded, "已归档 (N)"; opened, the archived to-dos newest first, in pages (title, size,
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
- **Manager**: the manager's line (section 5.3's table) and its output, as for an agent of
  an intent. After a failed launch it stays stopped with the reason until the user starts
  it (decision 76).
- A project with no intent: "no intents started yet: start one from the to-dos, or tell
  the manager what you want in the conversation".

### 6.2 The machines (the correction to decision 101)

Reached from "machines" at the bottom of the left column. The whole middle's width.

- **On top**: "page machine: desk-mini, number 4" (the `hub` row in force), and "two
  machines claim number 4" in orange when this machine saw a dispute. The emergency and
  `--keep` are the command line's (L3, L4): one line says so. "+ machine" (W7: its name;
  how this machine reaches it is the command line's, `machine route`, L1; pairing is N5's).
- **One card per machine**, the page machine first: name, "this machine" / "page machine",
  version (marked "differs from the page machine's: not synced"), connection (online;
  offline since; last sync); "detect again" (W33), "remove" (W7, asked once), "copy id".
  The card of this machine is open; others are folded. Opened:
  - **its harnesses**, a table: executable and version; the last version that passed the
    behaviour test, "not tested", or the failure; quota as last seen; "run the behaviour
    test" (W34, asked once: it uses real quota);
  - each project's approval mode there when it differs (W4);
  - **its streams' sync state** with the last error; "send it whole again" (W35) **only
    on a stream stopped by a failed check**, never on one stopped because versions differ
    (an exchange needs equal versions);
  - **load** (R20): read when the card opens and every 15 s while it is open and visible
    ([two-way]);
  - **processes, this machine only** (R19), read when the card opens and by "read again",
    never polled, in two groups: agents' processes (by agent; "found by the second
    marker" where so) and leftovers (whose marker names an agent that is not there, a
    generation its row has left, or a generation stopped or closed); select one or all,
    "end" (W30, asked once with the list), then each "ended", "still running" or "could
    not be checked: not signalled". This machine's sweeps that are not final show with
    their five states. Under the list, always, the one plain sentence (decision 97,
    sidecar.md 6.3): "A process whose environment the system does not show is not listed
    here. Anything else an agent left running can be ended by hand or by restarting the
    machine.";
  - **output files, this machine only**: each agent's size (with `-wal`), the total, a
    warning above 10 GiB;
  - **another machine**: processes and output files say "not read from here" (never an
    empty list): no peer call fetches them in N4 (section 16).

## 7. The right column

The conversation (decision 101), and "needs you" as a second choice on top (decision 128).

### 7.1 Conversation

The channel of what the left has picked: the project channel (its owner the manager) or
the intent's channel (its owner the teamlead). While the machines are in the middle, the
conversation stays the one that was open.

- **A thread replaces the channel** in this column, with "← i14 channel" at the top
  (decision 128): one conversation is visible at a time. Opening: "reply in thread" on a message, a
  task's node in the flow, a row of "needs you", an address.
- **Any message's thread is Slack's** (chat.md section 1), and most threads are not a
  task's: a teamlead @s the user in the intent channel, and the user replies under that
  message. Such a thread has no head: the root message, then the replies, each with its
  state line, then the input box, whose recipient is the channel's owner by default
  (chat.md section 2). The mock's screen 10 draws one.
- **A task's thread** is the same mechanism: its root is the system message posted when
  the task was made (chat.md section 1), and only a task's thread has a head. It starts with the task's facts: its name `i14#5`, kind, title, state,
  its line (its branch), its agent (a chip), its dependencies, what it was started with and what the harness
  reported it ran ("not reported"), its evidence. Then the root (the task made), and the
  replies: the worker's questions, the delivery card (its note **expanded whole** by
  default here: perf.md 3.4's "a task's detail shows delivery notes whole" is met in the
  thread), the findings' cards, the gate's card, the approvals' cards. A blind review's
  head names the worker made for it.
- **Messages** are windowed (`react-virtuoso` 4.18.24) and read in pages of 50 (perf.md
  3.1). Scrolling up reads the page before. A jump (from "needs you", an address) needs a
  read anchored at a message (section 14.1).
- **A message**: the author's mark and name (an agent: name and role; the user: "you"; the
  system: no mark, a quieter line), its time, its recipient as a chip ("→ teamlead", "→
  you"), its text as Markdown with its references drawn as chips (a task: `i14#5` and its
  title; an agent: its mark and name; section 3.4), its attachments, its state line
  (section 9), "reply in thread" with the reply count.
- **Its state line** (the user, 2026-12-02: «行», to the manager's amendment). **On the
  user's own message** that has an agent or a role as its recipient: always, in full
  (section 9), with "take back" while it waits. **On a message an agent or the system sent
  to an agent**: only while its delivery has not ended (not delivered, in progress) or
  when it ended in a failure (did not take effect, cannot be confirmed, not delivered with
  a reason, that is `moot`); **once it took effect it shows nothing**. In the quiet form
  (smaller, the second ink), never with "take back": only the sender may take back
  (W25). So an agent's or the system's message that waits or did not get through can be
  seen as such (B7: a message the system wrote only shows its state), and the channel is
  not filled with "took effect".
- **A long message** (over 4 KB): its beginning, at most 12 lines or 1,200 characters, and
  "show all" (perf.md 3.4).
- **System messages** are cards (section 8). A notice of a record whose one place is
  elsewhere is one line with a link: "feat/offline-core asks to merge a91e3b4 → merges".
- **The unplaced tail**: every post of the user in an intent channel is unplaced until the
  team's machine places it; it stands at the end, in the order written, marked "not placed
  yet", and "…: desk-mini offline" only while that machine is offline (chat.md 3.1).
- **New messages** arrive at the bottom; at the bottom the list follows; otherwise "N new"
  jumps down.
- **The input box** at the bottom: Markdown; Enter sends, Shift+Enter a new line;
  "attach" (W32). **The recipient is chosen in one place: the chip before the box**
  (chat.md section 2: a name in the text is not an @). A click on the chip, or "@" typed
  as the box's first thing, opens the picker (the existing popover): the manager, the
  teamlead, the intent's workers, each with its state; one at most; with none the chip
  says who gets it ("to the manager" / "to the teamlead"). A recipient that cannot take it
  is greyed with why ("closed"; for a blind worker outside its thread "not visible to it:
  it sees only its review's thread"). **An agent named in the text**, by "@" or by
  its name, is a reference only: drawn as its chip, sent as `<@agent:ID>` (3.4), it
  prompts nobody and does not change the recipient; the line under the box says who gets
  the message ("发给 teamlead；正文里提到的 worker-3 不会收到"). (The user, 2026-12-03, answering PROPOSED 22:
  «ok».) The draft is kept per
  place across a reload. Sending draws the message at once as "not delivered" (perf.md
  item 6).
- **Several messages in a row** (the user's input of 2026-12-02). Sending never waits for
  an earlier message: the box is free again at once, and the user can send the next. Each
  message shows at once at the bottom with its own state line. They are handled **one per
  turn, in the order written**, like a chat: all the user's messages are level 1 (order
  number 1000) and arrive in the order written, so B6 keeps that order. While they wait
  each says its place and how long it has waited ("not delivered · 2nd in line · 1 min");
  the one being handled says "in progress"; then each takes its end. A message to another
  recipient has its own line and does not wait behind these.
- **Take back** (W25), on the user's own message while it is "not delivered" and not
  ended (unclaimed, waiting, or not arrived), and nowhere else (decision 111). After the
  click: "take-back requested" until the row says which: "taken back", struck through;
  or "came too late: it was already handed", and then its own state.
- **What did not get through is told in the conversation** ([delivery.md](delivery.md)
  section 10): a thing the user sent that ends "did not take effect", "cannot be
  confirmed" or "not delivered" with a reason brings one system message that @s the user,
  posted by the side that wrote the end, **where the user did it** (decision 127, one rule
  for every kind): a message, in its own place (its channel or thread); an answer, in the
  thread of the approval or question card it answers, beside the card; a stop or a close,
  in the channel where its agent is (its intent's; the project's for a manager), in no
  thread. It is drawn as a card (section 8.1) and is an unread message to the user
  until read (7.2). The failed thing keeps its state where it is; nothing is resent or
  deleted.
- **Adding to a message by clicking the place** (the user's addition of 2026-12-02). **The
  input box starts empty, and nothing is added from what is on screen.** The user adds by
  clicking the thing itself, **in the code view only**, where nothing else names lines:

  | Where | "Add to message" puts into the box | After that |
  |---|---|---|
  | Lines picked in the code view (5.2) | Plain Markdown text: one line `src/sync/queue.ts L19-20`, then a fenced code block with the picked lines, language by the file's extension | **Ordinary text of the message**: the user can edit or delete it; nothing is stored beside the text, and it does not link back to the code |
  | A file in the code view | Its path, as text | The same |

  It is one mechanism, the message's text: there is no "context" field on a message and
  no reference form for a file or for lines. **A task is named by typing**, not by a
  button: "#" opens the completion (the tasks of the open intent, then the project's
  intents), or the user types `i14#9`; either is drawn as the task's chip and sent as its
  full id (section 3.4). A node and a thread's head have no "add to message" (5.1). A
  finding gets no reference form either: it is a card in its task's thread, and to talk
  about it the user replies in that thread, or names the task.
- **An intent channel before delegation** has no input box: "the channel opens when the
  intent is delegated". An ended intent's channel is read only.

**What counts as read** (W24; the user, 2026-12-02). The read position is one `upto` per place (chat.md
3.3), and moving it marks every earlier message to the user there as read. So the page
moves `upto` only up to the last message to the user **below which every message to the
user in that place has been on screen** (the page knows them from the unread list of
section 14.1); an unseen one keeps the position behind it. "Mark read" on a row of "needs
you" marks that place up to that message and says so: "marks this and every earlier
message to you in this place as read".

### 7.2 Needs you (where: decision 128)

**Three kinds, and only these** (README 5.2; decision 125): a gate waiting, an approval
pending, an unread message that @s the user. "Needs you" says "do something"; a system
message says "know it". **Its label carries no number** (the user, 2026-12-02): the
numbers are on the left's rows (section 4). Each group's head counts its rows in words
("关卡 1 条"), not in the needs-you style.

| Kind | A row | Read from | A click |
|---|---|---|---|
| A gate | A gate `waiting`: its name and title, its line, since when; "pass" / "fail…" on the row | `task` (the waiting-gate index) | The task's thread at the gate's card |
| An approval | An approval `pending` of any kind (command, file, permissions, question, denied): the agent, the task's name, since when; a denied card's time left, after which it leaves by itself ("not approved in time") | `approval` (the pending index) | Its thread at the card |
| A message to you | A message that @s the user, unread: first line, author, place; "mark read". **This includes the notice that something you sent did not get through** (7.1): it is a message to you like any other | Chat's unread list (section 14.1) | Its place at the message |

- Rows sort by kind, then oldest first. A row leaves when its source settles: the gate
  answered, the approval settled, the message read.
- **Nothing else is a row.** What only the user can resolve and is none of the three is
  shown where its object is, by section 3.2: a manager stopped after a failed launch, on
  its project's line on the left and on its own line; an agent whose close cannot complete
  or that left processes, in orange on its line (5.3); leftover processes, on the
  machine's card (6.2), read only when asked (sidecar.md 6.3).
- Sound and a desktop notification on a new row: as today (section 18).

## 8. Cards

A card is a system message drawn by its record, in its place in the conversation (chat.md
7). Answering on the card, or on its row in "needs you", is the same input. Every card has
"copy id".

### 8.1 Records that are only shown

| Record | The card |
|---|---|
| A task made (a thread's root) | "i14#12 implement: <title>" and "assigned to worker-3" or "not assigned"; the facts are in the thread's head |
| A task's delivery | "i14#12 delivered by worker-3", the note (whole in a task's thread, its beginning elsewhere), for a review the commit and the findings' count |
| A finding | Its level, text, state, the teamlead's decision |
| A line's handoff, the team's handoff | The handoff text, its beginning, "show all" |
| A merge request, its result | One line with a link to the project's merges (section 6.1) |
| An agent stopped, closed, restarted, waiting for quota | One line; a link to the agent |
| A reminder | One line, to whom |
| An intent abandoned or superseded | One line, a link to the successor |
| A to-do started (decision 134), in the project channel | One line: who started it, the to-do's title, and the new intent's chip ("mgr 开始了待办《…》→ i16 …"), which opens the draft; no recipient, so no state line and not under "needs you" |
| Something you sent did not get through (`delivery_failed`, to you) | One line that @s you: what it was (a chip to it), how it ended in the words of section 9; "mark read". Unread, it is a row of "needs you" (7.2) |
| Something an agent sent did not get through (to that agent) | The same line, quiet: it is the agent's to act on |

### 8.2 A gate (W26)

The gate's title and text; "pass" and "fail" (fail needs a reason). The answer carries
text only (inputs.md 2.2); a file goes into the thread as a message. **Every answer written
for the gate is listed, oldest first, each with its state line** (inputs.md 4.12: a second
answer is "answered by another answer"; a gate answer has a receipt, not a delivery,
inputs.md 1.2). The buttons stay while the gate waits. A gate answered whose answer row is
not here (a tail lost in an emergency, inputs.md 4.11) shows the task's result and "the
answer is not here". A gate whose predecessor was dropped says so and is
still answerable.

### 8.3 An approval (W27): command, file, permissions

- **Head**: "worker-3 asks to run a command" / "to change a file" / "for permissions", its
  intent and task, since when, "waiting for you" in violet.
- **Body**: the summary (the command and cwd; the file and its diff, drawn, or as raw text
  when it cannot be drawn; the permissions asked); the reason when given; "show the whole
  request" (R11, as text).
- **Options**: exactly those the harness offered, in its order, with the page's words for
  workriver's ids (accept, accept for this session, decline, cancel, amend the exec policy,
  amend the network rule, grant for this turn, grant for this session, deny); an
  `other:<n>` with the harness's own label. An amendment's payload under its button, as it
  came.
- **An answer is a delivery** (order number 300; inputs.md 2.3). **Every answer written is
  listed**, oldest first, each with its state line. While an answer of the user's waits or
  is in progress the buttons are hidden, so a second is not sent by a double click; one
  sent anyway waits, and is "not delivered: answered by another answer" when the first
  takes effect (delivery.md section 7). Took effect: "answered: accept", and the card folds
  to one line. An answer that ended without effect while the request is still pending:
  the buttons come back.
- **Settled without the user** ("the harness withdrew the request", "the agent restarted
  and the request ended with it"): one line, folded. An answer that could not be confirmed
  leaves the card to the request's own end (inputs.md 2.3: no uncertain answer closes a
  card).

### 8.4 A model's question (W27, kind `question`)

- A flat form (sidecar.md 5.5): each question its header, its text, its choices as radio
  buttons and, when `other` is allowed, a field "another answer". "Send" once all are
  answered.
- **After sending**: the answers, and the state line. Until N2.4 shows which frames prove an
  answer was taken, an answer to a question ends "cannot be confirmed" (sidecar.md 5.5's
  table): that is its state, and **its sentence is chosen by the request's kind**, as for a
  `denied` card: "sent; workriver cannot yet tell whether the model took your answer: look
  at the agent's output". By B7 each such end also brings the notice of 7.1 to the user:
  the plain consequence of the rules, not a case of its own, and gone when N2.4 can prove
  an answer and it ends "took effect".
- **A question marked secret** is refused by the adapter and has no card: a notice in the
  agent's place, "the agent asked for something workriver cannot show: a secret question";
  nothing in "needs you" (decision 91). An MCP server's form: the same, with its notice.

### 8.5 A denial by the automatic review: "approve one retry" (W27, kind `denied`)

- **Head**: "Codex's automatic review denied a command", the agent, since when.
- **Body**: the command, its cwd, the reviewer's rationale ("no reason given"). One
  sentence: "Approving lets the agent try once more. The original command stays declined;
  a retry is reviewed again and may be denied again."
- **One button**, "approve one retry", and "ends in 0:42", counting down to `expires`. For
  display only: the sidecar's timer decides.
- **At zero, still pending** (the agent's machine not heard): "time is up; waiting for the
  agent's machine"; the button stays; a click is refused by the rules that stand ("this
  offer had ended; nothing was sent").
- **After the click**: "submitting…", then "retry approval submitted; the agent sees it at
  its next step; the retry is reviewed again". **No "took effect" on this card** (inputs.md
  2.3): its state is `effect`, drawn in water with that sentence alone. What came of the retry is not
  shown; a retry is a new command in the agent's output (decision 92's stated limit).
- **Expired unanswered**: "not approved in time: recorded as declined", folded; it leaves
  "needs you".
- **An error reply**: "Codex did not take the approval; nothing was recorded".
- It holds nothing: the agent's line does not say "waiting for you" for it.
- **A review that timed out** (90 s) is a notice in the agent's place, no card.

## 9. The state of what the user sent

Everything the user sends shows one of the five words of [inputs.md](inputs.md) section
1.2, or "taken back", computed by the service (R24, P3) and drawn the same everywhere:
under the message, on the card, on the agent's line, in a machine's sweeps. A message, an
answer, a stop and a close are deliveries, whose nine states ([delivery.md](delivery.md)
B2) map onto the words; a gate answer and a sweep have a receipt.

| Words | Look | A delivery | A receipt | Beside the words |
|---|---|---|---|---|
| **not delivered** | Neutral, a hollow dot | No row yet; `unclaimed`; `waiting` | None yet | Why, when known, the first that holds: "desk-mini offline"; "nobody holds the role"; the hold reason ("this agent's running sidecar is older: delivered after its restart", for a message or a close; "…: this run cannot carry it", for an answer or a stop); else its place and its wait: "2nd in line · 3 min". "Came back 2 times" when `not_made` is above zero. "Take back" on the user's own message (7.1) |
| **not delivered**, ended | Neutral, a crossed dot | `moot` | — | The reason (below). Nothing to do: it is over |
| **in progress** | Amber, a moving dot (still under "reduce motion"), and how long | `handed`; `taken` | `accepted` (a sweep) | "in progress · 2 min"; on hover, when it was handed and, for a message, when the harness took it and in which turn |
| **took effect** | Water | `effect` | `confirmed` | By kind (below) |
| **did not take effect** | Neutral | `no_effect` | `not_accepted` | The reason (below) |
| **cannot be confirmed** | Orange | `unknown` | — | "cannot be confirmed", the agent's present state, and a link to its output since |
| **taken back** | Struck through | `taken_back` | `not_accepted`, `voided` | — |

| Kind | Took effect |
|---|---|
| Message | "took effect"; after its turn ended, nothing more, or "read, not answered" (`reply` `not_answered`, chat.md 3.2) |
| Approval answer | "answered: <option>". A `denied` card: its own sentence (8.5); a `question`: its answers |
| Stop (the user's) | "stopped" |
| Close (the user's) | "closed"; "closed; N processes are still running" when its outcome left some (5.3 row 5) |
| Gate answer | "answered: pass" / "answered: fail" |
| Sweep | Per process: "ended" / "still running" / "could not be checked: not signalled" |

**The reasons**, in the dictionaries, by code. A delivery's ([delivery.md](delivery.md)
section 4.1, its words):

| Code | Words |
|---|---|
| `agent_closed` | "not delivered: the agent is closed" |
| `no_target` | "not delivered: it is not there" |
| `agent_restarted` | "not delivered: the agent restarted since; look at it as it is now" |
| `turn_ended` | "not delivered: that turn has ended" |
| `request_ended` | "not delivered: the request has ended"; a `denied` card: "this offer had ended; nothing was sent" |
| `already_answered` | "not delivered: answered by another answer" |
| `intent_abandoned` | "not delivered: the intent is abandoned" |
| `not_visible` | "not delivered: it sees only its review's thread" |
| `input_lost` | Not shown: there is nothing to show it on |
| `refused` | "did not take effect: the harness refused it"; a `denied` card: "Codex did not take the approval; nothing was recorded" |
| `ended_otherwise` | "did not take effect: the turn ended another way" (a stop) |
| `no_output` | "did not take effect: the turn ended with no output" |
| `stopped` | "did not take effect: the turn was stopped first" |

A receipt's (inputs.md 1.2): `no_target` "it is not there"; `intent_abandoned` "the
intent is abandoned"; `voided` "taken back"; `already_answered` "answered by another
answer"; `not_waiting` "the gate is not waiting".

- **No resend, anywhere** ([delivery.md](delivery.md) section 11; decision 113): no
  button, no confirm, no "resent from". Whoever wants it sent again writes it again, as a
  new message.
- **A thing the user sent that did not get through** (an end "did not take effect",
  "cannot be confirmed", or "not delivered" with a reason) also brings one notice that @s
  the user (7.1). "Taken back" does not: the user did that.
- **A teamlead's own stop or close of a worker** is a delivery too (`origin` `local`). It
  is not the user's: the page shows it on the worker's line as the teamlead's ("closing…:
  by its teamlead"), not as the user's input, and its failure is told to the teamlead.

## 10. Every user action

Every user row of [permissions.md](permissions.md) and every input of
[inputs.md](inputs.md). "States": the five states of section 9 apply (an input), or the
answer comes back at once and a refusal shows in place.

| Row | Action | Where | Asks | States |
|---|---|---|---|---|
| W1 | Add a project | Left, level one, "＋" on the project list's head | — | In place |
| W2 | Edit a project | Left, level two's head, "⋯" → settings | — | In place |
| W3 | Repositories: add, edit the source, remove | Project settings | remove: once | In place |
| W4 | A project's approval mode on a machine | Project settings; a machine's card (middle) | — | In place |
| W5 | Archive | Project settings | once | In place |
| W6 | Start the manager again | The manager's line (project middle, manager); its reference lines on the left, level one's project row and level two's head (3.2: the one action a reference may carry) | — | In place, then the line |
| W7 | Register, remove a machine | Machines (middle) | remove: once | In place |
| W8 | New intent: title, goal, size, the teamlead's harness and model | Left, level two, "＋" on the intent list's head | — | In place |
| W9 | Edit title, goal, delegation note (`brief`), size | The intent's row "⋯" | — | In place |
| W10 | The teamlead's harness and model | The intent's row "⋯", draft only | — | In place |
| W11 | Rank | Drag or Alt+↑/↓ on the left | — | In place |
| W12 | Delegate | The intent's row "⋯", draft only | once | In place |
| W13 | Start the team again | The intent's row (state line and "⋯"); the teamlead's line | — | In place |
| W14 | Abandon | The intent's row "⋯", draft or delegated | once | In place |
| W15 | Supersede | The intent's row "⋯", draft or delegated | once | In place |
| W16 | Split | The intent's row "⋯", delegated | — | In place |
| W17 | Mark done | The intent's row, "finished, with the manager" | — | In place; the refusal names the condition not met |
| W18 | To-dos: add, edit, order, archive, restore | Project middle, to-dos; restore on an archived row | — (archive keeps the to-do, restore undoes it: no question) | In place |
| W18a | Start a to-do | Project middle, to-dos, "start" on its row | — | The user's start: the new draft picked on the left (the user, 2026-12-02); a manager's start does not move the page; a record card in the project channel either way (decision 134) |
| W19–W21 | Queue, turn, return | **Not on the page** (decision 74) | | |
| W22 | Post | The conversation's input box; never held by an earlier message (7.1) | — | **Five states**, with its place while it waits |
| W24 | Mark read | As the page reads (7.1), and "mark read" in needs you | — | — |
| W25 | Take back | On the user's own message while it waits (decision 111); the mechanism takes back any input, the page offers no other button | — | "take-back requested", then "taken back" or "came too late" |
| W26 | Answer a gate | Its card; its row in needs you | fail: a reason | **Five states** |
| W27 | Answer an approval, a question, a denied card | Its card; its row in needs you | — | **Five states** |
| W28 | Stop a turn | The agent's line (middle, agents) | — | **Five states** (a delivery) |
| W29 | Close an agent | The agent's line, in rows 7 to 15 | once | **Five states** (a delivery) |
| W30 | End processes | This machine's leftovers (middle, machines); an agent's listed processes: rows 1 to 3, row 5, a previous run's leftovers (5.3: a process it can name has an end button) | once, with the list | **Five states** (a receipt), per process |
| W31 | Resend | **Not on the page**, nor anywhere (decision 113) | | |
| W32 | Attach | The input box | — | With its message |
| — | Add to message (page only, no write) | Code view: floating beside picked lines, with "copy"; a file row's menu. **Not on a task's node or a thread's head** (the user, 2026-12-02); a task is named by "#" or by typing `i14#9` | — | Into the input box as text |
| W33 | Detect again | A machine's card | — | In place |
| W34 | Behaviour test | A harness on a machine's card | once | In place, then its result |
| W35 | Repair a stream | A stream stopped by a failed check, on a machine's card | once | In place; the exchange is N5's |
| L1–L5 | Route, serve, emergency, keep, detect here | **Command line only**; the page shows who holds the role and a dispute | | |

The page never offers what the inventory does not give the user: the T-rows (a teamlead's
`task assign`, `agent start`, `agent resume`, `finding decide`, `merge request` …) are not
on the page. The user asks the teamlead in its channel.

## 11. Empty, loading, offline, error

| Situation | What the page shows |
|---|---|
| No project | Middle: "Add your first project", the form of W1 and the command line beside it, copyable. Right: one line "pick a project" |
| A project with no intent | Section 6.1 |
| An intent not delegated | Middle: its flow is empty, "delegate it to a machine to start" with the row's action; right: section 7.1 |
| An intent with no lines yet | Flow: "the teamlead has made no line yet" |
| Loading a view | The view's frame at once (title line, switch, input box), a quiet placeholder where the list will be; never a spinner over the page. A list keeps what it shows while it reads again |
| Loading a page of history | A thin line at the top of the list; the anchor holds |
| The service cannot be reached | A bar across the top: "connection to workriver lost; trying again", the time of the last change seen. What is shown stays; input boxes keep their drafts; sending is held "not sent yet" until back; then every open view reads again |
| The page machine changed under the page (a read refused) | "The page machine changed; reloading", then a reload (chat.md 3.3) |
| This machine does not serve now | The sign-in page: "this machine does not serve the page now: page machine is <name>" when known |
| A machine offline | Its intents' rows "offline since 14:02"; its inputs "not delivered: <machine> offline" |
| A refusal of a write | In place, in the service's words from the dictionaries; the code kept for "copy details" |
| A failed read | In its place: "could not read: <words>" and "try again"; never an empty list or a zero in its place |
| Not here | "not here" (section 3.3) |

## 12. The page's text

- Every string through the dictionaries in `i18n/`: English, Chinese, Japanese, in step.
- **Words chosen by kind**: an option's text by its workriver id; a `denied` and a
  `question` card's sentences by the request's kind; a reason by its code.
- **Not translated**: the harness's own words (an `other:<n>` label, a `notice`, a
  rationale, a raw frame), commands, paths, ids, commits; in mono where they are code.
- Times: relative under a day, then the date; the full time on hover.
- Layout holds in all three languages (DESIGN.md).

## 13. Keyboard, narrow width, accessibility

| Key | Does |
|---|---|
| ⌘K / Ctrl+K | Go to: projects, intents and tasks by name (`i14`, `i14#5`) and title |
| ⌘B / Ctrl+B | Fold the left column |
| ⌘\ / Ctrl+\ | Fold the right column |
| 1 / 2 / 3 (outside a text field) | The middle's choice: flow / code / agents (a project: merges / to-dos / manager) |
| G then M | The machines in the middle |
| G then C / G then N | The right column: conversation / needs you (decision 128) |
| Alt+↑ / Alt+↓ | On the left: the previous / next row; on a picked intent's row: move it |
| Esc on the left column | Back to the projects (level one) |
| Esc | Back from a thread; close a popover or a dialog |
| Enter / Shift+Enter | Send / new line |
| J / K in a list | Next / previous message or node; R opens its thread |

Focus is visible: an ink ring (section 4; on the dark left column, its own ink). Every action is a named button; a state line is text,
not only colour; the moving dot is still under "reduce motion". A card's buttons are
reached by Tab in the harness's order.

**Narrow width** (the user, 2026-12-02)

| Width | Layout |
|---|---|
| ≥ 1280 px | Three columns |
| 960 to 1280 px | The left column folds to a strip (it opens over the middle); middle and right side by side |
| < 960 px | One column at a time, and a bar at the bottom with three places: "projects" (the left column with its two levels, machines included), "work" (the middle), "conversation" (the right column). The needs-you number is on "projects", over all projects (the user, 2026-12-02); "conversation" carries none, as the right column's label carries none. The conversation is shown first. A task's node opens its thread in "conversation"; a link in the conversation to an agent opens "work" |

## 14. What the page asks of the local API

The API is not built yet. This is its requirement list, for the slice that builds the
local API and for N4. Every read is authorized as its R-row, every write as its W-row.
**Every read and mark-read of chat carries the page machine the page was loaded under,
number and machine** (chat.md 3.3) **[one-way]**; a refusal makes the page reload. Where a
call needs something the ports or the fixed interfaces do not have, it says so: those are
**requirements for the API slice to design and have reviewed** (section 19), not designs
of this file.

### 14.1 Reads

| Call | R-row | Returns | Bound | Served by |
|---|---|---|---|---|
| `GET /api/session` | — | The user, the page machine (number, machine, name), this machine, versions | — | Exists in kind |
| `GET /api/projects` | R1, R15 | Level one: open projects with their manager's line, their count of intents under way and their needs-you count; archived count; whether a machine is offline or differs | All open projects | `projects`; the needs-you count from the gates' and approvals' indexes and `chat_order`'s mention index, per project: **requirement**, a count by project (19, item 11) |
| `GET /api/projects/{id}/sidebar?after=` | R1, R15 | Level two: one project's intents under way (draft, delegated) in rank order: name, title, size, machine and its connection, README 5.2's state, needs-you count; ended count; the other projects' needs-you count for "← 所有项目" | Paged by code.md 4.6 at 200 | `intent(project_id, rank)`; unread from `chat_order`'s mention index |
| `GET /api/projects/{id}/intents?state=ended&after=` | R4 | Ended intents | 50 | `intent` |
| `GET /api/projects/{id}` | R2, R2a | The project, its repositories | — | `projects` |
| `GET /api/projects/{id}/todos?after=` | R21 | The `open` to-dos in rank order: title, text, size, `added_by`, when; the count of `archived` ones | 50 | `todo(project_id, rank)` where `open` |
| `GET /api/projects/{id}/todos?state=archived&after=` | R21 (decision 135) | The `archived` to-dos, newest first, each with when it was archived | 50 | `todo(project_id, state, updated_at)` (data.md 6.1) |
| `GET /api/projects/{id}/merges?after=` | R9 | Section 6.1's merges, by intent rank then request id; never `queue_no`, `merge.state`, `with_turn` | 50 | The merges port's unqueued tail (its ceiling, perf.md 6) |
| `GET /api/intents/{id}` | R4, R5, R6 | The intent and team rows, the lines with their merge requests and results, the teamlead's line, earlier attempts, **the counts of its tasks by state** | Lines: all (120 at most in the year set) | **Requirement**: a count by state on the tasks' intent index (a named read of `work`) |
| `GET /api/intents/{id}/tasks?after=` | R7 | Tasks for the flow: id, name (`i14#5`), line, kind, state, agent, blind, dependencies, title | 500 a page | `work` |
| `GET /api/names?project=&name=…` | R4, R7 | The intents and tasks the names typed in the box or in ⌘K (`i14`, `i14#5`) name now in the project, with their ids, titles and kinds; the page sends ids (section 3.4) | All the names of one box, in one read | `intent` by (project, `no`) among intents with no successor; `task` by (intent, `no`): **requirement** if `work` has no such named read |
| `GET /api/tasks/{id}` | R7, R8 | A thread's head: the task's facts, its evidence; a gate's answers with their five states | — | `work`; gate answers: **requirement**, `gate_answer` by task (a named read of `inputs`) |
| `GET /api/chat?place=&before=&limit=&hub=` | R14 | A page back from the newest or from a cursor (chat.md 4 `read`); each message with author, recipient, a long text's beginning, attachments' rows, its record's fields, **its delivery's state as section 9's words, the reason, its place in the line and the time it has waited, `not_made`, the hold reason, the take-back request**, **the names of the ids in the page's texts**: one map, for every reference and every bare full id found in them, to its kind, its page name (`i14`, `i14#5`, an agent's name), title and attempt, or "not here" (section 3.4), and **the reply count of each root** | 50, clamped 1..200 | `read` exists; reply counts: **requirement** (19, item 1); the ids' names: **requirement** (19, item 8) |
| `GET /api/chat?place=&around=<message id>` | R14 | A page around a message, with cursors to older and to newer; for the jump and `#m-…` | 50 | **Requirement** (19, item 1) |
| `GET /api/chat?place=&after=<cursor>` | R14 | A page forward from a cursor: catching up after a hidden tab, scrolling down after a jump | 50 | **Requirement** (19, item 1) |
| `GET /api/messages/{id}` | R14 | One message whole (`full`) | — | Exists |
| `GET /api/messages?ids=` | R14 | Beginnings (`beginnings`) | 200 ids | Exists |
| `GET /api/unread?place=&after=` | R15 | The user's unread messages in a place (rows, not counts), for "needs you" and for 7.1's read rule | 50 | **Requirement** (19, item 1); chat has `unread` as counts only |
| `GET /api/needs?after=` | R1, R10, R15 | Section 7.2's three kinds | 100 | Gates, approvals: their indexes; messages: the line above |
| `GET /api/inputs/{id}` | R24 | One input with its state: its delivery's, or its receipt's | — | `inputs`, `delivery` |
| `GET /api/approvals/{id}` | R10 | The approval, its answers with their deliveries' states, options or form, `expires` | — | `inputs`, `delivery` |
| `GET /api/approvals/{id}/request` | R11 | The whole request as text | One | P8 for another machine (N5) |
| `GET /api/agents?project=&intent=` | R12, R24 widened (19, item 14) | Agent lines with section 5.3's situation (rows 1–3, 8, 9 for this machine's agents only); **the user's stops and closes that have not ended, and the last that ended, each with its state**; what waits for it (5.3: the message it is held at and since when, the count waiting, the hold reasons); the previous run's leftovers count from the recorded sweep outcome | Live: all (200 at most); closed: 50 | `agents`; orders: **requirement**, `agent_order` by agent (a named read of `inputs`); what waits: `delivery`'s two indexes (data.md 6.2) |
| `GET /api/agents/{id}/waiting?after=` | R12, R24 widened (19, item 14) | The waiting list of 5.3, in B6's order: kind, sender, first line, place, wait, `not_made`, hold reason, a link to the thing | 50 | `delivery`'s waiting index (owner, agent, order number, arrival number); the first lines by `beginnings` |
| `GET /api/agents/{id}` | R12 | One line, as above | — | As above |
| `GET /api/agents/{id}/output?after=&before=&end&raw=` | R13 | A page of output rows, the `seq` read up to; `raw` on request | 500 rows or 4 MiB | `agents`; another machine: P8 (N5) |
| `GET /api/agents/{id}/processes` | R19 | Its live processes, when its output view opens | One agent | `agents`, this machine only |
| `GET /api/lines/{id}/diff?commit=` | R17 | The line's change against its base, or one commit's, in its repository: changed files and their diffs; the line's commits | Large ones paged by file | P11 on the team's machine; on one machine the same function locally. **Requirement**: the commits' list of a line |
| `GET /api/attachments/{id}` | R16 | Row and bytes | — | P7 for another machine (N5) |
| `GET /api/machines` | R3 | Machines, versions, connection, sync state, harness rows, quota, the page machine and a dispute; output file sizes **for this machine** | — | `projects`, `sync`, `agents` |
| `GET /api/machines/{id}/processes` | R19 | This machine's agents' processes and leftovers, and its sweeps that are not final with their five states | This machine | `agents`; sweeps: **requirement**, `agent_order` by machine |
| `GET /api/machines/{id}/load` | R20 | Samples | The last hour | P12 |

### 14.2 Writes

One `POST` per W-row of section 10, each taking the exact target the user saw: a stop the
agent, generation and turn; a close the agent and generation; a sweep the list (pid, start
time, marker) as shown, only entries with a marker; an approval answer the request and the
option id or the form's answer; a gate answer pass or fail with text; a post its place, at
most one recipient, and the page's draft id **[one-way]**; a take-back the input's id.
Each answers at once with the row written or the refusal with its code. There is no
resend (decision 113).

### 14.3 Pushed and read

- **One change stream** (`GET /api/changes`, server-sent events; R22): a notice says what
  kind of record changed; the page then reads; the stream carries no content.
- **What the notices carry today**: each owner's notice is a set of flags (chat: messages,
  deliveries, read positions; work; merges; projects), made from the store's commit report,
  which names tables, not rows. With that, item 15 holds for chat (the open place's newest
  page is one seek) and **not for work**: any task's change re-reads the open intent's
  tasks and the left column. **Requirement** (19, item 2): notices carry a bounded set of
  scope ids in each owner's terms (chat: the channel; work and merges: the intent; agents:
  the agent), and "everything" past the bound or for a whole content.
- **Per view, at most one read in flight**; notices during a read make one more read after
  it. A hidden tab reads nothing and reads once when shown (forward from its cursor, 14.1).
- **An agent's output head**: on the same stream, only for the agent whose output is open
  (the page says which), at most one per 200 ms (sidecar.md 3.3).
- **Read when asked, never polled**: processes, the whole request, a diff, a long message,
  `raw`.
- **Read on a timer while visible**: load, every 15 s on an open machine card ([two-way]).
- **Counted on the page only**: the denied card's countdown, "in progress · 3 min", how long
  a message has waited (from the read's `created_at`, data.md 6.2), relative times. They
  decide nothing.

## 15. Performance (perf.md section 2, N4's items)

| Item | Tier (aim / blocking) | How it is met |
|---|---|---|
| 1 Click, typing, @ completion, expand | 100 / 200 ms | The input box is its own component; the @ picker filters the agents already loaded; expand reads only a long message's rest |
| 2 Switch to an intent (also the large one) | 200 / 500 ms | Two reads at once: the intent (with its lines and the counts by state) and the last page of its channel. Item 2's "task list" is **the intent's nodes in view** (the manager's reading, section 19, item 3). **At 500 ms the title line, the line key, the counts by state and the nodes in view are drawn and take a click, and the channel's last screen is usable.** The large intent's first layout is item 16's, measured from the data's arrival, with a placeholder until then: the one case where the nodes come later than 500 ms; measure both |
| 3 Open a channel (the long one) | 200 / 500 ms | The last 50 by the covering index; windowed. The spike met the blocking tier at 297 ms p95 and missed the aim: instrument the list's mount and bottom alignment first, as it recommends |
| 4 Open a task thread (the long one) | 200 / 500 ms | As item 3, plus the thread head's one read |
| 5 Open a task's detail | 200 / 500 ms | A task's detail is its thread's head: one read beside item 4's |
| 6 Own message shown "not delivered" | 100 / 200 ms | Drawn from the draft at send, replaced by the written row by its draft id |
| 7 "Not delivered" → "in progress" and on, one machine | 100 / 300 ms | The chat notice (deliveries); the newest page of the open place |
| 9 Someone's message shown, one machine | 300 ms / 1 s | The same; the list appends without moving the reader |
| 11 Paging up 50 | 300 ms / 1 s | `firstItemIndex` lowered by the page's count in one update (the spike: 33 ms, no displacement) |
| 12 Scrolling 10 s | No dropped frame / ≥ 30 fps, no frame over 100 ms | Windowed lists everywhere (left column, conversation, output, waiting list, merges); the flow draws only the nodes in view (React Flow's `onlyRenderVisibleElements`); Markdown only for drawn rows; images sized before they load |
| 13 First open to usable | 2.5 / 5 s | The left column and the current view's reads first; Mermaid, diff2html, the layout library loaded when first needed; no task on open over 50 ms |
| 14 Agent output, one machine | 500 ms / 2 s | The `head` notice, then a read after the last `seq` |
| 15 Partial refresh | as 9 | Chat: met with today's notices. Work: needs 14.3's scope ids |
| 16 Flow's first layout, large intent | 1 / 1.5 s | One DAG of 1,500 nodes laid out in a Web Worker (`@antv/layout`'s dagre, top to bottom); a placeholder where the graph will be until then. To measure first in N4: dagre on 1,500 nodes in one graph, which the per-line columns of the second draft avoided |
| 20 (page half) | items 6, 7, 9 hold | Coalesced notices; one read per view in flight |
| Many things changing at once | items 1, 2, 3, 12 hold | The left column re-reads once per burst; rows keyed so only changed rows draw. For work, as item 15 |

Measured as perf.md section 5 says: Playwright scripts under `frontend/web/perf/`, marks
only with `?perf=1`.

## 16. What is not in N4

- **Another machine's** processes, output file sizes and the sidecar situations (5.3 rows
  1 to 3, 8, 9): no peer call fetches them; the page says "not read from here". They need
  **new peer rows in permissions.md 7.2**, for the manager to plan with N5.
- Fetching another machine's output, attachments, diffs and an approval's whole request
  (P7, P8, P11), pairing, repair's exchange (N5). The page shows their states from what is
  recorded.
- Changing the page machine from the page (L2 to L4).
- Search of messages, reactions, editing, deleting, direct messages, presence, push to a
  phone, several devices, pins (chat.md 8). Find within an agent's output.
- The whole repository's tree in the code view.
- A merge queue's order, a turn, sending back (decision 74).
- Running a command as the user, an agent's terminal, seating anything. **The desktop
  client is in N4** (decisions 138 to 143; [client.md](client.md), slices C1 to C3 of
  section 21), with a terminal of its own that is the user's plain shell and no part of
  the page. An iOS shell is not.
- Answering an MCP server's form (decision 91). A sandbox agent (README 9.2).

## 17. One-way choices in this file

| # | Choice | Why it is costly to change |
|---|---|---|
| P1 | Addresses name objects by id (3.3) | Links get shared and kept |
| P2 | Every chat read and mark-read carries the page machine (number and machine) | chat.md 3.3 |
| P3 | The service computes the words of section 9, the reasons, a waiting delivery's place and its hold reason; the page never works them out from rows | One place for the rules |
| P4 | Every write names the exact target the user saw | inputs.md 2.4 |
| P5 | A post carries the page's draft id; one message per draft id | A retry after a lost answer must not post twice |
| P6 | The change stream carries no content: a notice says what changed, the page reads it (that a notice also says where is 21.2, item 2) | Scope stays in the reads |
| P7 | The page gets its data only through `/api`, on the origin that serves its files: nothing in the HTML, nothing from the process, no mock inside the page (decision 141) | The page's files, and later the layer that serves its data, are split out without changing the page; the client is only a window ([client.md](client.md)) |
| P8 | The page has no call into the desktop client and does not know it runs in one (decision 142) | A page is content agents write into; a path from it to the client's shell would be theirs |

The layout, words, colours and numbers are two-way.

## 18. Kept as today (the manager's decision, not asked)

The first draft asked these; both are two-way and recommend today's behaviour, so N4 does
it and the user can say otherwise:

- **Sound and desktop notification**: off by default; a switch in settings; on, a new row
  in "needs you" sounds and shows a notification while the page is open.
- **The look**: the dark left column, the river colours, the system font, presentation.md.

## 19. Reading questions and requirements, for the manager

Not the user's to decide.

1. **Chat reads the page needs that chat.md 4 (fixed, one-way) does not have.** All are
   additive and served by the indexes that exist (`chat_order`'s place index, its mention
   index, its key for a message's `pos`), with no new table: (a) `read` anchored at a
   message id, with cursors to older and to newer, saying what it does when the anchor is
   in the unplaced tail; (b) a forward page from a cursor; (c) a paged list of the user's
   unread messages in a place; (d) reply counts for a page's roots. To be added to chat.md
   4 and reviewed before the API slice builds them.
2. **Notices with scope ids** (14.3). Today's notices are flags from a commit report that
   names tables. Carrying ids changes the store's hook (code.md 4.5, `on_commit`: it would
   report changed keys per table, or let an adapter read them from the changeset it has),
   every owner's notice type, the coalescing subscription (one pending set, not one flag),
   and what an apply and a whole-content replacement report. It fits code.md's rule "a
   notice may say more than changed, never less". Decide it with the API slice's design, as
   a change to code.md 4.5 and chat.md 4.
3. **perf.md item 2's "task list"** means the intent's nodes in view (the manager's
   reading, written in section 15). For the large intent's first layout, perf.md item 16
   (data arrives → laid out, 1.5 s, a placeholder until then) gives a later bound than item
   2's 500 ms; N4 measures both, and if the layout cannot meet item 2, perf.md item 2's
   words for the large intent are the manager's to revisit.
4. **Named reads to add when their tables are built**: `agent_order` by agent and by
   machine (orders not final, for the agent's line and a machine's sweeps); `gate_answer`
   by task; a count of tasks by state per intent; a line's commits for the code view.
5. **New peer rows** (16): another machine's processes, output sizes and sidecar
   situations, for N5.
6. **A waiting delivery's place** (7.1, 9): a named read of `delivery`, the count of
   waiting rows of that agent before it on the waiting index (data.md 6.2). Its cost grows
   with the place; a page asks it only for the waiting messages it shows.
7. **The hold reason** (decision 122) needs what the agent's running sidecar stated in
   `hello` (`carries`). That is the binding's, on the agent's machine, and not synced: on
   the page machine it can be read for its own agents only. For another machine's agent
   the reason is "not read from here" until N5 gives a peer read or the agent's row keeps
   what its present generation carries (a column for the manager to weigh against
   data.md).
8. **Names on the page machine** (3.4, decision 133). No change to chat.md section 4, to
   data.md section 3 or to the command line: agents see and write full ids. The page's
   service needs: a scan of a page of message texts for references and bare full ids, and
   **batched named reads of tasks, intents and agents by a set of ids** (each with its
   page name, title and attempt, through the reader's scope that `access` builds,
   permissions.md rules 3 and 4), if `work` and `agents` have none;
   and a read of an intent by (project, `no`) and of a task by (intent, `no`) for typed
   names. Only for the conversation: an agent's output page has no map (PROPOSED 20
   answered: the output is the record).
9. **Where the notice for a failed answer, stop or close is posted**: settled by decision
   127 (7.1). delivery.md section 10 and README 3.4's row 127 are written on the delivery
   branch, not here.
10. Done in the second draft and kept: sidecar.md 6.4's force-ended worker (nobody starts
    it again, T17); README 8's "leftover processes" sentence.
11. **A needs-you count per project** (section 4, level one and the back link): gates
    waiting and approvals pending by project, and the user's unread mentions by project.
    Gates and approvals live in machine streams with `intent_id` (and an approval's agent):
    a gate and an intent's agent's approval are counted through the project's intents, so
    the count costs in proportion to its intents under way; **a manager's approval belongs
    to no intent (data.md `approval`, a manager's too) and is counted by its agent's
    project**. Measure with the large set.
12. **Archived to-dos** (6.1, decision 135): done in this draft: R21 now reads the archived
    to-dos and their count, data.md 6.1 names the index, and W18 has `todo restore`.
13. **presentation.md changes with N4** (section 2): violet (`--you`) changes only in
    "picked": it marks where the user acts (what waits for you, the primary button, a
    switch's picked choice, a link); the selection outline, the file selected in the tree
    and the focus ring take the ink mark; orange (`--hold`)
    means "look at this: it cannot be confirmed, cannot complete or cannot be reached". Its
    colour table is rewritten when N4's page is built, with this file's rules moved into
    `docs/design/ui/`.
14. **The waiting list's read** (5.3; 14.1's `GET /api/agents` and
    `GET /api/agents/{id}/waiting`) is a new requirement on permissions.md: the user may
    read, for an agent they may read (R12), every delivery of it that has not ended: its
    kind, its sender, its first line, its place, its state and its hold reason, whoever
    sent it (the user, the system, the manager, a teamlead, a worker). R24 today gives only
    the user's own inputs and "held at an unconfirmed message, N behind it"; the manager
    proposes widening R24 to this. The row's exact text is for that change of
    permissions.md, not written here.

## 20. Hand-over note

**What this draft is.** The third draft of N4's page, on the branch after next was merged
into it (delivery.md and revision 3.5). It applies the user's seven fixed points of
2026-12-02 and their later inputs and decisions (section 0), keeps what the review of the
first draft settled, and applies the manager's decisions on the review of the third draft
(section 0, item 23). Docs only; nothing was built or measured. Besides this file and its
mock, the branch changed, for the user's decisions 129 to 135: README (section 3.4's rows,
5.1, section 8 as this file's summary, the file table), [chat.md](chat.md) section 7 (the
to-do's record card; where a failed delivery's notice is posted, decision 127),
[data.md](data.md) 6.1, [permissions.md](permissions.md) (W18, W18a, R21),
[changes.md](changes.md); and, from the first draft's review, [sidecar.md](sidecar.md) 6.4
(a force-ended worker is started by nobody, as T17).

**What it does not settle.** (Section 21, written later, plans all of it: the slices
that build each requirement, and what each changes in its fixed file.) The requirements of section 19 are the manager's to plan
with the API slice; four of them change fixed files (chat.md 4's reads, code.md 4.5,
permissions.md R24 for the waiting list, presentation.md's colour roles) and need a review
of their own. Names change none since decision 133: data.md 3 and the
command line stay as they are. The flow as one DAG moves the large intent's layout risk
onto dagre with 1,500 nodes in one graph (section 15, item 16): measure it first.

**PROPOSED: choices of this file put to the user.** One line each, to answer
yes or no. **Nothing is left open**: the user answered 1 to 20 on 2026-12-02 and 21 to 23
on 2026-12-03; each says how. The mock draws each answer as answered; it does not draw 21
to 23.

1. （用户 2026-12-02 已答：«替换»，决定 128。）点流程里的任务时，它的线程在右栏打开、替换频道，顶上有“← i14 频道”，一次只看一个对话。
2. （用户 2026-12-02 已答：«可以»，决定 128。）“代码”一次看一条线：按分支选，看它相对基线的改动或其中一个提交；左边改动的文件树、右边 diff，沿用现在的代码视图；没有仓库的线不出现。
3. （用户 2026-12-02 已答：«可以»，决定 128。）中栏除了“流程 / 代码”，再加第三个切换“agent”：左半是这个 intent 的 agent 列表，右半是选中 agent 的输出。
4. （用户 2026-12-02 已答：«提议 4： 行»，默认打开待办。）选中项目时，中栏只放项目自己的东西：跨 intent 的合并请求、待办（就是路线图，决定 129）、manager 和它的输出；不再列 intent。中栏的切换“合并 | 待办 | manager”默认打开待办。
5. （用户 2026-12-02 已答：«行»，决定 128。）“需要你”放在右栏，作为“对话”旁边的第二个选择；标签上不带数字（用户 2026-12-02 后来定的）。
6. （用户 2026-12-02 已答：«行»。）已读位置只推进到“这之前发给你的消息都在屏幕上出现过”的那条；没看到的那条会挡住它。
7. （用户 2026-12-02 已答：«第7 行»。）窄屏（小于 960 px）一次一栏，底部一条栏“项目 / 工作 / 对话”，默认先显示对话。
8. （用户 2026-12-02 已答：«行»，决定 128。）任务的名字用 `i14#5`（intent 编号 + intent 内从 1 起的任务号），名字里不带线；intent 写作 `i14`；页面和 agent 都只用这一种写法。
9. （由决定 133 回答，取代原提议：agent 看到的和写的都只用完整 id；`i14#5` 只是页面对 id 的画法，页面把 id 画成小块，你在输入框里打的名字在发送时换成完整 id；命令行、chat 的 post 和后台逻辑都不变。）
10. （用户 2026-12-02 已答：问了«unit过多颜色不够怎么办»，对 manager 的方案说«行»。改成：线没有颜色，节点上只写分支名；点图例里的一条线，它的节点加深色框、其余变淡；图例可以整个收起成“▸ 8 条线”，页面记住。）
11. （用户 2026-12-02 已答：«行»，照提议做。）agent 输出视图的顶上放“等着给它的东西”列表，按真正的投递顺序列出（第几位、种类、谁发的、第一行、等了多久、回来过几次、为什么卡住），默认折叠成一个数字。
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
22. （用户 2026-12-03 已答：«ok»。）收件人只在一个地方选：输入框前的小块（点它，或在输入框最前面打“@”，打开选择器）；正文里提到的 agent，不管是打“@”还是直接写名字，都只是引用：画成小块、发送时存成引用，不叫起它，也不改收件人；输入框下面一行写明谁会收到。
23. （用户 2026-12-03 已答：«可以是可以»。）README 5.3：没有任何列标记 spike；分支前缀就是工作的种类，不在 `feat/`、`fix/`、`chore/`、`spike/` 之内的分支会被拒绝。

## 21. N4 in full: the slices, the local API, the client

The plan of N4, in the form of [sidecar.md](sidecar.md) section 14. Sections 1 to 19 say
what the page is; this says in what order it is built, on what, and how each part is
accepted. The client's own rules are in [client.md](client.md). Names of files, routes,
types and tests are **[two-way]**. **PROPOSED, not confirmed** marks a proposal of the
manager's the user has not answered; **OPEN n** is a question for the user (21.9).

### 21.1 Where N4 starts

**On `next` when this was written** (commit 6251569): the store and the unit; the chat
crate (`post`, `read` back from the newest, `full`, `beginnings`, `unread` as counts,
`mark_read`, `request_void`, `subscribe`); `access` (tokens, principals, `authorize`);
`projects`, `work`, `merges` (the commands of W1 to W17 and T1 to T13a as functions, their
paged reads); `delivery`; `agents` (the consumer, the real runtime, T14 to T17, `show`,
`list`); the sidecar crate with the fake harness; `http` with **one route,
`GET /api/sidecar`**; `node`, which only tests start.

**Not there, and N4 cannot be built without it:**

| Missing | Needed for | Built by |
|---|---|---|
| Every route but `/api/sidecar`; the user's sign-in on the new entry; the change stream; the page's files served | Everything | A1 |
| An executable that runs `node`; the generator of [perf.md](perf.md) section 5 (`small`, `year`) | The page's development, its tests and every measurement | A0 |
| **`inputs`** ([code.md](code.md) 4.3): `counter`, gate answers and their receipts, `approval` and its answers, `agent_order`, a sweep's receipt. Today a trait of 16 lines and four stand-ins that `node`'s caller gives (`Unbuilt`, `Others`) | The user's post (its `ord`), take back, a gate's answer, an approval's answer, the user's stop and close, a sweep: W22, W25 to W30 | A2 |
| Chat's four reads of section 19 item 1; `delivery`'s reads for the page; names by id and by number; needs-you counts | The conversation, "needs you", the left column's numbers | A3 |
| Output pages and `head` for the page; an agent's situation (5.3's table); `metrics` | The agents view, the machines | A4 |
| A line's diff and commits; attachments (a table and bytes on disk) | The code view; files on messages | A5 |
| To-dos as decisions 129 to 135 made them, an intent's size (the code has the earlier to-do: a text and "done") | The project's to-dos, the left column's size | A6 |
| Notices that say where (section 19 item 2) | perf item 15 for work, "many things changing at once" | A7 |
| The routes of the agents' commands (T-rows; the functions exist) | A scripted agent that acts through the real entry, without which no test can make a task change under an open page | A8 |

Two of these are owed by earlier segments and land here because the page is their first
user: `inputs`, the routes and the generator are N1's by README 9.1 and were never built;
"approvals through `inputs`", the output reads and `head` are N2.5's by sidecar.md 14.1.
**N4 builds them** (A2, A4), on the fake harness; N2.5 keeps what is Codex's (the mapping
of its requests, already N2.4's) and has no daemon work left. The new command line
(`cli`) and `brief` are **not** N4's: they need the routes A1 and A8 build and nothing of
the page; they are the cutover's, with `workriver serve`, `open` and `status`
([client.md](client.md) section 3).

**N4 is one machine.** `sync` and `link` are N5's. Until `sync` exists, "project state is
current" is answered by `projects`: this machine serves the page and writes P, so it is.
What another machine would add is shown from recorded rows and exercised in N5 (21.5).

**Rules every slice keeps:**

- Each slice is its own branch from `next`, mergeable alone, with the whole suite green:
  `cargo test --workspace`, the old page's `pnpm test`, and the new page's tests. The old
  system on `next` is not touched except where a table says so.
- **Before the cutover a schema change edits version 1 in place**: no data of the new
  model exists anywhere, so no migration is written.
- **The page gets its data only through `/api`** (decision 141) **[one-way]**: relative
  paths, nothing put into the HTML by the service, nothing read from the process, the
  files and the API under one origin. So the page's files, and later the layer that serves
  its data, can be split out without changing the page. It also decides the sample data:
  **the page has no mock mode**; `dev:mock` and `mock/demo.json` go, and the demo is a
  profile of the generator (`demo`), read through the real daemon.
- A dependency before hand-written code (code.md 4.1), each named in its delivery.

### 21.2 The local API

Section 14 lists the calls; this fixes what they share and what each slice adds. A handler
takes the parameters, calls one module function, and turns the result into an answer
(code.md 4.3); what one view reads from several owners is assembled by a module, not by a
handler:

- **`views`** (new, a row for code.md 4.3; owns nothing, as `brief`): one read view, the
  owners' read functions, one answer. The left column with its counts, a page of a
  conversation with states and names, "needs you", an agent's line with what waits. **The
  five words and the reasons of section 9 are one function here** (P3), tested against
  section 9's tables row by row; the answer carries the word and the reason as codes, and
  the dictionaries hold the text.
- **`files`** (new, a row for code.md 4.3): the `attachment` table and the bytes on disk;
  material `server/files/{store,target}.rs`.

**Conventions** (A1 builds them; every later slice uses them):

| | |
|---|---|
| Who calls | The page's session cookie, or a bearer token (an agent's, the user's command line). One `Caller` is made at the entry and passed to the module function, which authorizes as its row. The Host and Origin guard of the present entry stays |
| Sign-in | As today (permissions.md rule 10; material `server/access/auth.rs`, `http/{session,guard}.rs`): the user's token is a file of the data directory; the page gets a session for a one-time code in its address. The code comes from `workriver open` (the cutover's); until then from the dev executable |
| A refusal | One shape: what it was (not authenticated 401; refused, with the row, 403; not valid or not in the state, 422; not here, 404; a fault that may pass, 503; a broken store, 500), **a stable code**, its parameters, and the service's own English sentence. The page shows the dictionaries' text for the code, and the service's sentence when the dictionaries have none, so no refusal is hidden. The modules' errors are sentences today: each slice gives a code to the refusals its routes can meet |
| A page | `{ items, next }` (code.md 4.6); `next` is opaque and comes back as `after`. Limits are clamped as section 14.1's "Bound" |
| Chat | Every read and mark-read carries the page machine the page was loaded under (P2); the refusal's code makes the page reload |
| Writes | One `POST` per W-row, naming the exact target (P4); a post carries the page's draft id (P5) |

**The one push channel**: `GET /api/changes`, server-sent events (R22; an agent's token is
refused).

- Its first event names the stream, the daemon's start and the page machine. A new start
  or another page machine: the page reads every open view again.
- **A notice carries no content** (P6): per owner, what kind of record changed and where
  (below). One pending notice per subscriber: while the page is slow, notices join (kinds
  by "or", places by union, to "everywhere" past the bound); nothing queues.
- **An agent's output head** comes on the same stream, for one agent: the page says which
  by `POST /api/changes/output` with the stream's name and the agent (or none). At most
  one per 200 ms.
- The service's subscribers are fed by each owner's `watch`, which `node` connects once
  (code.md 4.5). Nothing polls.
- Known limit: a browser allows six connections to one origin on plain HTTP, so about five
  tabs of the page in one browser; the client and a second browser are not affected. Not
  handled.

**The routes, by the slice that builds them.** Section 14.1's names; "exists" means the
module function is on `next`.

| Slice | Reads | Writes |
|---|---|---|
| A1 | `session`; `projects` (without counts); `projects/{id}` and its repositories; `projects/{id}/sidebar` (without counts) and `…/intents?state=ended`; `intents/{id}` with lines, team and merge results; `intents/{id}/tasks`; `tasks/{id}` (without gate answers); `projects/{id}/merges`; `agents` and `agents/{id}` (the row only); `chat` back from the newest, `messages/{id}`, `messages?ids=`; `machines` (rows only); `changes` | W1 to W17 (exist); W24 mark read (exists) |
| A2 | `inputs/{id}`; `approvals/{id}`; a gate's answers in `tasks/{id}`; the user's stops and closes in `agents` | W22 post, by the one post function that W23, T18 and T19 share (none exists: only the modules' own notices post today); W25 take back; W26; W27; W28; W29; W30 |
| A3 | `chat` with `around` and `after`, reply counts, each message's delivery in section 9's words, the names of its ids; `names`; `unread`; `needs`; the counts in `projects` and `sidebar` | — |
| A4 | An agent's situation and what waits, in `agents`; `agents/{id}/waiting`; `…/output`; `…/processes`; `machines` whole; `machines/{id}/processes`; `machines/{id}/load`; `approvals/{id}/request`; the head on `changes` | W33, W34 (carried out on this machine) |
| A5 | `lines/{id}/diff`; `attachments/{id}` | W32 attach |
| A6 | `projects/{id}/todos`, open and archived; an intent's size in every intent read | W18, W18a; size in W8 and W9 |
| A7 | Places in every notice | — |
| A8 | R-rows as an agent reads them (the same routes, the agent's scope) | T1 to T17 (exist); W23, T18 and T19 (A2's post); T20 (A5's attach) |

W35 (repair a stream) and everything of another machine are N5's; the route answers "not
on one machine" until then.

**The four requirements that change fixed files.** Each is written into its file by the
slice that builds it, as that slice's first commit, and reviewed with it.

1. **[chat.md](chat.md) section 4, three reads and one field (A3).** All additive, on the
   indexes that exist.
   - `read_around(view, scope, place, at: MessageId, limit, hub)`: the message, up to half
     the limit older and the rest newer, with a cursor each way. `at` in the unplaced
     tail: the newest page, as `read` gives it, with no cursor to newer. `at` in another
     place, not here, or not readable by the scope: "not here", never an empty page.
   - `read_after(view, scope, place, after: Cursor, limit, hub)`: a page towards newer
     from a cursor a page gave; the page that reaches the end carries the unplaced tail
     and no cursor to newer. `Page` gains `newer`.
   - `unread_messages(view, scope, within, after, limit)`: the reader's unread messages as
     rows (each as a page gives a message), `within` one place, one project, or all.
     **Order: by channel as the mention index has it, then `pos`**: oldest first inside a
     channel, and no order across channels by time, since clocks of different machines
     are not compared (README door 7). "Needs you" therefore lists a channel's unread
     together; section 7.2's "oldest first" holds inside a kind's channel.
   - A root in any page carries `replies`: the count of its thread on the place index.
     Its cost grows with the thread; measured on the year set with the 800-reply thread
     and the twenty over 300 on one page (A3's acceptance), and if that misses item 3 the
     count is kept by chat (a local derived table, code.md checklist row 2), not before.
2. **[code.md](code.md) section 4.5, notices that say where (A7).**
   - **The contract [one-way]**: an owner's notice says what kind of record changed, as
     today, and **where**: a bounded set of ids in the owner's terms, or "everywhere". A
     notice may say more places than changed, never fewer; "everywhere" is always right.
     Where: chat, the channel; `work` and `merges`, the intent; `agents`, the agent's
     place (its intent, or its project for a manager); `delivery` and `inputs`' approvals,
     the agent; `inputs`' gate answers, the intent; `projects`, the project. Past 32 ids
     **[two-way]**, and for a whole content, "everywhere".
   - **How [two-way]**: an adapter registers, with each table's shape, the column that is
     its place. The store reports per changed table the values of that column among the
     changed rows, from the transaction's changeset (a write's and an apply's alike; a
     row whose changeset record lacks the column is looked up by its key before the
     commit); a local table reports "everywhere". `Sqlite::on_commit` hands that to the
     adapters' one function, which makes the owner's notice. The coalescing subscription
     keeps one pending notice and joins.
   - **The page's rule**: a view reads again when a notice's kind concerns it and its
     places hold an id the view shows, or say "everywhere". A1 sends "everywhere" from
     the first day, so no page code changes when A7 lands.
3. **[permissions.md](permissions.md) R24, widened (A4).** Added to the row: "for an agent
   the user may read (R12): every delivery of it that has not ended, whoever sent it,
   with its kind, its sender, its first line, its place, how long it has waited, the
   times it came back, its state and its hold reason; and the user's last stop and last
   close of it that ended." Allowed: the user. Nothing else of the row changes.
4. **[presentation.md](../ui/presentation.md)'s colour roles (P1).** Three rows of its
   colour table: violet (`--you`), "what waits for you, and where you act" (no longer
   "what you picked"); orange (`--hold`), "look at this: it cannot be confirmed, cannot
   complete or cannot be reached" (no longer "an agent waits in its terminal"); and the
   ink mark (`--ink`; the left column's own ink), "what is picked, and focus". P1 writes
   them, since P1 is the first to draw by them; the old page on `next` keeps drawing a
   selection in violet until it is deleted, and nobody ships it. The rest of this file
   moves into `docs/design/ui/` at the cutover, as CLAUDE.md says.

### 21.3 The slices of the local API (Rust)

Tests are in Rust, through the real entry: a real `node` on a temporary data directory and
a free port, data made up through the owners' own functions, agents on the fake harness;
never the user's data or a running service. "Makes real": which of section 14, and which
rows of the inventory, become one test case each (README 9.1 item 31).

| # | Builds | Where | Size |
|---|---|---|---|
| **A0** The dev daemon and the generator | An executable of the development build, `workriver-next` (a `[[bin]]` behind a feature; the product's `main.rs` is untouched): `serve --data --port` runs `node` with the real runtime and the fake harness as its only harness, takes the page machine's role on a new directory, and, until A2, is given for `inputs` the stand-ins the tests use today (moved from the tests under the same feature, and deleted by A2); `open` prints the address with a one-time code; `seed --profile small\|year\|demo --seed N` writes through the owners' functions, the stream of each row as the writer matrix says (perf.md 5). The fake harness's script gains one line, `call METHOD PATH JSON`: the scripted agent calls the local API with its own token, as an agent's command line does | `crates/workriver/src/bin/`, `crates/workriver/src/dev/` (new); `workriver-sidecar/src/testing.rs` (one line kind) | M (about 1,800 lines with tests) |
| **A1** The entry | `http` as a folder: the router, sign-in and session, the guard, the refusal's shape, paging on the wire, the page's files (the build embedded; an unknown path that is not `/api` answers the page), `changes` with its subscribers, the handlers of 21.2's A1 row. `node` gives the entry the modules. The modules' errors get codes | `http/` (the present `http.rs` becomes `http/sidecar.rs`), `node.rs`; a `code` beside each refusal in `projects`, `work`, `merges`, `agents`, `access` | L (about 3,500) |
| **A7** Notices that say where | 21.2 item 2 | `workriver-store` (the registry's place column, `on_commit`), each owner's `store.rs` and `sqlite.rs` (its notice), `workriver-chat` (`ChatChanged`, the subscription), `http/changes.rs` | M (about 1,500) |
| **A2** `inputs` | The module of code.md 4.3, whole: its tables and port; the counter (the trait in `inputs.rs` and `Unbuilt.counter` go); writing each input with its `ord` and order number; **the post** (one function for W22, W23, T18 and T19: `access` builds the scope and the routing, a message written on the page machine's side takes the next `ord`, chat's `post` writes it); the take-back request; taking up gate answers and sweeps in order, with their receipts; an approval made, settled and gone from the sidecar's notices (X19; the consumer hands them over); the answers, stops and closes `delivery` reads at arrival (`Others::void`, `answer`, `request_gone` and the approval half of `waits_on_user` go). The sweep itself is N2.3's: A2 writes the order and its receipt | `inputs/` (new: `mod.rs`, `store.rs`, `sqlite.rs`), `agents/mod.rs` (`Others`), `agents/consumer.rs` (the request notices), `delivery/` (what it reads of an answer), `node.rs`, `http/` | L (about 4,500; README 9.1 items 21 to 27 on one machine come with it) |
| **A3** The conversation's reads | 21.2 item 1 in the chat crate; in `delivery`, the reads of code.md 4.3's row (a thing's state, a waiting delivery's place and wait, an agent's hold, the waiting list); in `work` and `agents`, reads by a set of ids, an intent by (project, number), a task by (intent, number), a count of tasks by state; `views`: a page of a conversation, `names`, `needs`, the counts | `workriver-chat`, `delivery/` (reads only), `work/`, `agents/` (reads only), `views/` (new), `http/` | L (about 3,500) |
| **A4** Agents and machines for the page | An agent's situation by 5.3's table (rows 1 to 3, 8 and 9 from the runtime's observation, this machine); the page's reads of an output file through the sidecar crate's reader, with `raw`; the head; an agent's and a machine's processes and the sweeps not final (N2.3's process read); `metrics` carried over as a module (code.md 3); the whole request of an approval; R24 widened | `agents/` (reads; the head's path from the consumer), `metrics/` (new, from `server/machines/metrics/`), `views/`, `http/` | L (about 3,000) |
| **A5** Code and files | A line's diff against its base and one commit's, and a line's commits, by `workriver-scan` in the repository's place on this machine (`projects::places`), authorized as R17; `files`: the table, the bytes, W32 in the post's unit, R16 by the message's right | `views/` (the diff), `files/` (new), `http/` | M (about 2,000) |
| **A6** To-dos and size | `todo` as [data.md](data.md) 6.1 has it (title, text, size, rank, `open` / `started` / `archived`), W18 with archive and restore, W18a in one unit across `projects`, `work` and chat (the record card), R21 in both orders; `intent.size` in W8, W9 and every read | `projects/`, `work/` (size; the draft a start makes), `http/` | M (about 1,500) |
| **A8** The agents' routes | One handler per T-row and the agents' reads; nothing new behind them (the post is A2's, the attach A5's: those two routes come with them) | `http/` | S to M (about 1,000, most of it the inventory's test cases) |

A0, then A1. After A1: A7, A3, A5, A6 and A8 in any order and together. A2 and A4 after
N2.3 is merged (they change `agents/consumer.rs` and read its processes); A4's orders
after A2.

### 21.4 The slices of the page

**Where the new page lives until the cutover: in the same package, beside the old one.**
`frontend/web/src/next/` holds the new page's own folders (`app/`, `api/`, `projects/`,
`intents/`, `chat/`, `agents/`, `code/`, `machines/`, `attention/`), with an entry of its
own, `next.html`, which the new `http` serves at `/`; the old `index.html` and its folders
stay as they are for the old binary. What section 2 keeps (`ui/`, `content/`, `lib/`,
`i18n/`, `attachments/`, `session/`, `theme.ts`, `index.css`) is **one copy, used by
both**, changed in place. At the cutover the old folders are deleted and `src/next/*`
moves up one level: a move, no rewrite. Turned down: a new directory `frontend/next/` (the
kept half would be copied and drift for weeks); rewriting in place (the old page's tests
and the old binary's page would break on `next` before the cutover removes them).

**Reused, adapted, dropped**: section 2's table stands. What it does not say:

| | |
|---|---|
| As is | `ui/`, `lib/`, `theme.ts`, `index.css`'s tokens, `attachments/`, `session/`, `content/diagram/`, `code/{files,load,select}.ts` and `FileDiff`, `agents/Mark.tsx`, `attention/{sound,notice}.ts`, `machines/format.tsx`, `api/http.ts` and the load log |
| Adapted (rewritten over the new calls, the drawing kept) | `content/{Markdown,Prose,Chips}` (the chips of 3.4; the bare URL, below), `conversations/Turns.tsx` → `chat/`, `work/{Nodes,layout,Findings,GateForm}` → `intents/` and `chat/cards/`, `code/{CodeLayer,Commits,useCode}`, `agents/Agents.tsx`, `machines/{Machines,Settings}`, `attention/NeedsBar` |
| Dropped at the cutover | Section 2's list, and `mock/`, `api/{actions,terminal,session}.ts`'s old calls, `app/App.tsx`, every `select.ts` over the old whole-state snapshot. `@xterm/xterm` leaves this package: it is the client's ([client.md](client.md)) |
| New dependencies | `react-virtuoso` 4.18.24 (MIT; chat.md 9); a URL detector (OPEN 1); `@playwright/test` (Apache-2.0, development only) |

- **The dictionaries are split by domain** in P1 (one i18next namespace per folder of
  `src/next/`, three files each), so slices built at once do not edit one file. The test
  that the three languages are in step runs over all of them.
- **A bare URL** (decision 136): where it ends is the earlier of two answers, the present
  CJK boundary rule (`cjkAutolinks`) and the library's; no URL pattern of our own; plain
  text that is not Markdown uses the same detector. Built in P2. The library: OPEN 1.
- **Idle cost is designed in, not tuned afterwards** (the present page idles at about a
  third of a core in WKWebView; the report could not name one cause). Nothing runs while
  nothing on screen changes: no animation without a thing in progress on screen (the
  moving dot animates `transform` or `opacity` only, and only while its row is drawn); a
  time that is shown ("in progress · 3 min", "idle since", a countdown) is redrawn by one
  timer at the coarsest step its text needs (a minute; a second only while a denied
  card's countdown is on screen); a hidden window runs none; nothing polls. **PROPOSED,
  not confirmed**: an acceptance number for it (OPEN 3).

**The tools.** Three kinds of test, and which acceptance uses which:

| Kind | Tool | For |
|---|---|---|
| **[unit]** | vitest with happy-dom, as today (`pnpm test`; `src/**/*.test.{ts,tsx}`), the `api/` functions replaced by a fake of the module | Logic (the words by code, a name typed and recognised, the read position's rule, a URL's end, the notices' rule of 21.2) and a component alone |
| **[e2e]** | Playwright (`frontend/web/e2e/`), Chromium, against `workriver-next serve` on a temporary directory seeded `small`, signed in by `open`'s code; agents are fake-harness scripts with `call` lines | Every user action of section 10, one test per row; what a live change does to an open page |
| **[perf]** | Playwright scripts under `frontend/web/perf/` (perf.md 5), on `year`, headless Chromium for the tiers; WebKit for idle cost | Section 15's items |

| # | Builds | Needs | Size |
|---|---|---|---|
| **P0** The layout's number (a measurement; its script is kept under `perf/`) | `@antv/layout`'s dagre on the large intent's graph as the generator makes it (1,500 nodes, 120 lines, edges across lines), in a Web Worker, 50 runs, in Chromium and in WebKit. **Before P3 is planned in detail** (section 20). If p95 is over 1.5 s: the same with dagre's cheaper rankers, then `@dagrejs/dagre`, then elkjs `layered` (EPL-2.0, about 1.5 MB, which the build keeps out of Mermaid today), and the first that holds item 16's blocking tier with the least added size is P3's | A0's `year` (or the graph's shape alone) | S |
| **P1** The shell and the left column | `src/next/app/` (the three columns, their widths and folds, the addresses of 3.3, the narrow layouts, the keys of section 13, ⌘K), `api/` (the calls, the stream's client with one read in flight per view and the hidden tab's rule, the load log re-pointed), `projects/` (level one and two, the numbers, the footer, settings, every action of W1 to W17 on its row), section 11's frames (loading, lost connection, not here, a refusal in place); `presentation.md`'s three rows | A1; the numbers with A3 | L (about 4,500) |
| **P2** The conversation | **First: the long channel alone** (the list over `GET /api/chat` on `year`, the 60,000-message channel: open, page up, jump to a message, catch up forward), measured before anything is drawn on it; the spike met item 3's blocking tier at 297 ms and missed its aim, so the list's mount and its bottom alignment are instrumented first. Then: a message with its state line and its place in the line, threads in place of the channel, a task's thread head, the input box (the recipient's chip, names typed, drafts, attach), take back, the unplaced tail, what counts as read, the chips and the hover hint of 3.4, a bare URL | A1 for the list; A2 to post; A3 for jumps, states and names; A5 to attach | L (about 5,000) |
| **P3** The flow | The goal and note, the line key (pick, many lines, fold), the counts, the DAG by P0's library in a worker with its placeholder, nodes, a pick that opens the thread and a chip that picks the node. A state's change redraws its node and lays nothing out again; a new task or dependency lays out in the worker while the old picture stays | A1; A7 for item 15; P2 for the thread | M to L (about 3,000) |
| **P4** Code | The line picker, the commit picker, the tree and the diff as today, "newer commits", picked lines with the floating "add to message" and "copy" | A5; P2 for the input box | S to M (about 1,200) |
| **P5** Agents and output | The list, the line by 5.3's table, what waits and the waiting list, stop, close, end processes, the output's rows with windowing, pages and the head, a row's raw frame, processes | A4, A2 | L (about 3,500) |
| **P6** Needs you and the cards | Every card of section 8 in `chat/cards/`; "needs you" with its three kinds and its actions on the row; the sound and the notification | A2, A3; P2 | M to L (about 3,000) |
| **P7** The project and the machines | Merges, to-dos (add, edit, order, archive, restore, start), the manager's view (P5's parts); the machines' cards | A6; A4; P5 | M (about 2,500) |
| **Z** N4's acceptance | Section 10 whole in one run; "many things changing at once"; every item of section 15 on `year` with the report perf.md 5 asks for; the three languages and the narrow widths on every view; the daemon's memory (below); what the page's build weighs. Then README 9.2's N4 row is checked off | Everything | M |

**PROPOSED, not confirmed** (the manager's plan): in Z, the daemon's resident memory on
`year` with no page connected, with one page open and idle for 120 s, and after the
scripted session, reported with no budget (OPEN 6).

### 21.5 What is real and what is faked before N2.4 and N3

Until the Codex adapter (N2.4) and Claude's (N3), every agent in N4 is the fake harness: a
real sidecar process, a real file, the real protocol, and a scripted program in place of
the model.

| | Before N2.4 / N3 | How the page is still built |
|---|---|---|
| **Exercised for real, end to end** | Every state of a delivery for a message, a stop and a close (the five words, the place in the line, came back, taken back, the notice of what did not get through); a hold at an unconfirmed message (the script `silent`) and a stop that waits for the harness (`late`, decision 137); the agent's line in `starting`, `working`, `idle`, `stopped`, `lost`, `closed` and a close that waits; the output's `prompt`, `message`, `delta`, `turn`, `tool` (with its process), `notice`, `state` rows and the head; a request the script raises with options, its answer, one answer in progress, a request gone with its generation; gates; to-dos; merges as records; everything of chat | — |
| **Shown from recorded rows, the round trip not real** | The option sets a real harness offers; a `question`'s form; a `denied` card and its minute (the time limit on a request that holds nothing is N2.4's core change); usage and the turn's diff; a file change's diff in a `tool` row; `compacted`; a real raw frame; `runs_model` and `runs_version` | The generator writes these as rows (an output file's rows, `approval` rows) in the shapes sidecar.md fixes; the cards and rows are drawn and tested from them; the answer's path is the generic request's, which is real |
| **Not before their slice** | `waiting_quota`, the restart message, the reminders, the harness table's detection with models (N2.6); the behaviour test (N3); processes, leftovers and "end processes" for real (N2.3: until it is merged A4 and P5 read the generator's rows) | The same |
| **Not on one machine** | Anything of a second machine: "not placed yet: desk-mini offline", "not delivered: desk-mini offline", a machine's card for another machine, sync states, "not read from here" | The generator writes a second machine's rows as that machine's stream; drawn from them. Behaviour is N5's |

### 21.6 The client's slices

[client.md](client.md) has the rules; the client is `frontend/desktop/`, its own Cargo
workspace, and touches nothing else.

| # | Builds | Needs | Size |
|---|---|---|---|
| **C1** The window | The Tauri 2 application: one window with the `page` webview on the daemon's address; the bundled "service not running" page with "start the service"; finding the core's executable and the three commands (until the cutover the dev executable stands for them: `status` is added to it); a second start brings the window forward; closing stops nothing. **Its first commit tries two webviews in one window** (OPEN 2) | A0, A1 | M (about 1,200) |
| **C2** The terminal | The bundled terminal view (xterm.js) in the `terminal` webview, the pty in the client's process, the pane's show, hide and height; client.md section 4's six checks | C1 (the pty and the view alone can be written before it) | S to M (about 700) |
| **C3** Packaging | The two packages of decision 143 in workriver's tap; the bundle's signing as OPEN 7 answers | The cutover's executable | S |

### 21.7 Acceptance

Named tests; a slice is accepted when its tests are in the suite and green, and its
measured items are attached with their numbers. One case per row of the inventory comes
with the slice that builds the row's route (allowed; refused for every other principal;
refused outside its state), and is not listed again.

**A0** — `seed_twice_with_one_seed_is_the_same_database`;
`seed_year_has_perfs_shapes` (the counts and shapes of perf.md 1);
`every_seeded_row_is_in_its_writers_stream`; `the_store_opens_what_seed_wrote`;
`dev_serve_takes_the_role_and_answers_session`; `a_scripted_agents_call_is_authorized_as_that_agent`.

**A1** — `sign_in_by_code_once_then_by_session`; `no_session_no_answer` (every route but
sign-in); `a_foreign_host_or_origin_is_refused`; `a_refusal_has_its_kind_code_and_row`;
`a_failed_read_is_503_never_an_empty_list`; `paging_reads_each_row_once` (per paged route,
with a row moved between pages); `limits_are_clamped`;
`a_chat_read_under_another_page_machine_is_refused`; `the_stream_refuses_an_agent`;
`a_commit_reaches_the_stream_once_joined` (many commits while the reader is slow: one
notice, nothing queued); `a_restart_is_seen_by_the_streams_first_event`;
`the_page_is_served_and_an_unknown_path_is_the_page`; `nothing_is_written_into_the_html`
(decision 141); `each_write_of_w1_to_w17_answers_the_row_written`.

**A7** — `a_task_change_names_its_intent_only`; `a_message_names_its_channel_only`;
`an_applied_packet_names_the_same_places_as_the_write_did`;
`a_whole_content_says_everywhere`; `past_the_bound_it_says_everywhere`;
`joined_notices_never_lose_a_place`; `a_local_table_says_everywhere`.

**A2** — README 9.1 items 21 to 27, the cells that one machine has
([inputs.md](inputs.md) 4.1, 4.2, 4.5 to 4.9, 4.12, 4.13), each through the routes:
`a_post_takes_the_next_ord`; `one_message_per_draft_id`;
`take_back_while_waiting_and_too_late_after_handed`; `a_gate_answer_is_taken_once_and_a_second_is_already_answered`;
`an_approval_appears_from_the_sidecars_notice_and_is_gone_with_its_generation`;
`one_answer_in_progress_per_request`; `an_answer_that_does_not_fit_is_refused_when_written`;
`a_stop_without_a_turn_and_a_close_without_a_generation_are_refused`;
`the_users_close_while_starting_waits`; `a_sweep_has_its_receipt_per_process`;
`node_starts_with_no_stand_in` (`Unbuilt` holds nothing of `inputs`).

**A3** — `around_a_message_gives_both_cursors`; `around_one_in_the_unplaced_tail_is_the_newest_page`;
`around_one_elsewhere_is_not_here`; `forward_reaches_the_tail_and_stops`;
`unread_rows_are_by_channel_then_pos`; `reply_counts_are_right_at_zero_and_at_800`;
`each_word_of_section_9` and `each_reason_of_section_9` (one case per row of its tables);
`a_waiting_messages_place_is_its_real_turn` (levels and arrival mixed);
`names_of_a_page_are_one_read_per_kind` (the count of port calls asserted);
`an_id_the_reader_may_not_read_is_not_here`; `a_typed_name_resolves_in_its_project_only`;
`a_superseded_number_names_the_present_attempt`; `needs_has_three_kinds_and_no_other`;
`the_counts_of_a_project_are_its_gates_approvals_and_unread`; the query plans of each new
read on `year` (perf.md 3 item 5).

**A4** — `each_row_of_5_3s_table` (one case per row, the first that holds);
`another_machines_agent_shows_rows_10_or_4_only`; `output_pages_from_the_end_and_back`
(500 rows or 4 MiB); `raw_only_when_asked_and_none_for_a_delta`;
`the_head_comes_for_the_open_agent_only_and_at_most_five_a_second`;
`the_waiting_list_is_in_handing_order`; `a_hold_reason_is_what_hello_stated`;
`processes_are_read_when_asked` (no read without the call);
`load_is_the_last_hour`; R24 widened: `the_user_reads_what_waits_for_an_agent_whoever_sent_it`.

**A5** — `a_lines_diff_is_base_to_head_in_its_repository`; `one_commits_diff`;
`a_line_with_no_repository_has_no_diff`; `a_manager_is_refused_code`;
`an_attachment_is_read_by_its_messages_right_not_its_hash`; `a_post_and_its_file_commit_together`.

**A6** — `a_todo_is_added_edited_ranked`; `archive_and_restore_to_the_end`;
`a_started_todo_is_never_written_again`; `start_is_one_packet` (the draft with title,
goal and size, the to-do `started`, the card); `the_card_has_no_recipient_and_no_delivery`;
`a_reading_of_todos_leaves_out_what_was_ranked_after_it_began`; `size_is_carried_and_shown`.

**A8** — the inventory's cases for T1 to T17 through HTTP (T18 and T19 with A2, T20 with A5).

**P1** — [unit] `an_address_names_ids_and_survives_a_supersede`;
`a_view_reads_once_however_many_notices_came`; `a_hidden_tab_reads_nothing_then_once`;
`a_notice_elsewhere_reads_nothing`; `the_number_means_only_needs_you`. [e2e] one test per
row W1 to W17 of section 10; `back_to_level_one_keeps_the_middle`;
`a_lost_connection_keeps_what_is_shown_and_the_drafts`; `the_page_machine_changed_reloads`;
`narrow_is_one_column_with_its_bar`. [perf] items 1 and 13; the left column's request, its
draw and its update when an intent starts or stops needing the user (perf.md 2).

**P2** — [perf, first] items 3, 4, 11 and 12 on the 60,000-message channel and the
800-reply thread, with the list's mount and alignment reported apart. Then [unit]
`the_read_position_stops_at_an_unseen_message_to_you`; `a_typed_name_becomes_its_id_at_sending`;
`an_unknown_name_stays_text_and_says_so`; `an_id_in_code_is_shown_as_written_with_its_hint`;
`a_url_ends_at_the_earlier_of_the_two` (the research's 33 inputs as its fixture);
`an_agent_named_in_the_text_prompts_nobody`. [e2e] W22, W24, W25, W32;
`several_messages_in_a_row_each_show_their_place`; `a_thread_replaces_the_channel_and_back`;
`a_jump_from_an_address_lands_on_the_message`; `a_new_message_follows_only_at_the_bottom`.
[perf] items 6, 7 and 9.

**P3** — P0's number, attached. [unit] `a_state_change_lays_nothing_out_again`;
`a_picked_line_dims_the_rest_and_keeps_the_layout`. [e2e] `a_node_opens_its_thread_and_a_chip_picks_its_node`;
`the_key_folds_and_is_remembered`. [perf] items 2 (both intents; the large one's nodes
against item 16 as section 15 says), 15 (with the count of requests), 16, 12 on the graph.

**P4** — [e2e] `a_line_is_picked_and_one_commit`; `picked_lines_go_into_the_box_as_text`;
`newer_commits_reads_on_a_click_only`. [unit] the present `code/` tests, kept green.

**P5** — [unit] `each_row_kind_of_the_output`. [e2e] W28, W29, W30;
`close_is_not_disabled_while_starting`; `the_stops_hint_only_while_something_waits`;
`a_worker_closed_has_no_start`; `take_back_from_the_waiting_list`. [perf] item 14; item
12 on a long output.

**P6** — [unit] `each_card_from_its_record` (one per row of 8.1 to 8.5, from the
generator's rows); `a_denied_card_counts_down_and_leaves`. [e2e] W26, W27 on the card and
on the row of "needs you"; `a_second_answer_is_listed_as_answered_by_another`;
`what_did_not_get_through_is_a_row_until_read`; `needs_you_has_no_fourth_kind`.

**P7** — [e2e] W18 (each of its five), W18a by the user (the draft is picked) and by a
scripted manager (the page does not move); `merges_show_no_queue_and_no_turn`; W33, W34,
W7 on a machine's card.

**Z** — the report of perf.md 5 for every item of section 15, both tiers; "many things
changing at once" (60 intents, 20 changes a second, 60 s) with items 1, 2, 3 and 12 again;
`every_row_of_section_10_in_one_run`; `no_string_outside_the_dictionaries` and the three
languages in step.

**C1** — `the_page_webview_has_no_ipc` (a script in a page from `127.0.0.1` finds no
Tauri interface); `not_running_shows_the_start_and_starts`; `a_refused_serve_shows_the_commands_words`;
`quitting_leaves_the_daemon_and_its_agents`; `a_second_start_raises_the_window`;
`the_window_signs_in_by_its_own_code`. Measured in the window, by the report's method:
memory after load and idle, and idle CPU (OPEN 3).

**C2** — client.md section 4's checks, one test each: `the_page_cannot_call_the_pty`;
`a_pty_command_from_another_label_is_refused`; `the_terminal_view_navigates_nowhere`;
`open_takes_no_program`; `no_socket_carries_the_pty` (the client listens on nothing);
`the_shell_has_nothing_of_workrivers_in_its_environment`. And `it_is_a_login_shell_with_a_terminal`;
`resize_reaches_the_shell`; `the_shell_ends_with_the_client`; CJK input and paste, by hand.

**C3** — on a clean account: the core alone runs the service and a browser opens the
page; the client installs after it and opens the same page; each upgrades alone.

**The measured items, their budgets, and where each is first held** (section 15 has how
each is met; the tiers are perf.md's, aim / blocking at p95 on `year`):

| Item | Budget | First held in |
|---|---|---|
| 1 Click, typing, completion, expand | 100 / 200 ms | P1; again in every slice |
| 2 Switch to an intent, the large one too | 200 / 500 ms | P3 |
| 3 Open the long channel | 200 / 500 ms | P2, first |
| 4 Open the long thread; 5 a task's detail | 200 / 500 ms | P2 |
| 6 Own message drawn | 100 / 200 ms | P2 |
| 7 "Not delivered" to "in progress" | 100 / 300 ms | P2 |
| 9 Someone's message shown | 300 ms / 1 s | P2 |
| 11 Paging up 50 | 300 ms / 1 s | P2, first |
| 12 Scrolling 10 s | no dropped frame / 30 fps, none over 100 ms | P2 (channel), P3 (graph), P5 (output), P1 (left) |
| 13 First open | 2.5 / 5 s | P1; again in Z |
| 14 Output produced to shown | 500 ms / 2 s | P5 |
| 15 A task's change to its node, and only that view's requests | 300 ms / 1 s | P3 with A7 |
| 16 The large intent's first layout | 1 / 1.5 s | P0, then P3 |
| 20, the page's half; many things at once | items 6, 7, 9; items 1, 2, 3, 12 | Z |
| Idle CPU, **PROPOSED, not confirmed** | OPEN 3 | every page slice in WebKit; C1 in the window |

### 21.8 What can be built at once

Who touches what. Two slices in one row of "together" share no file but `http/`'s router
(one line a route) and, for the page, `app/`'s table of views (one line a view).

| When | Together | Not together, and why |
|---|---|---|
| Now, beside N2.3 | **A0**; **P0** (on the graph's shape alone); **C2**'s pty and view | — |
| After A0 | **A1**; **C1** | — |
| After A1 | **A7**, **A3**, **A5**, **A6**, **A8** (five Rust slices: A7 edits each owner's notice in `store.rs` and `sqlite.rs`, a few lines each, so it merges first or last among them, not in the middle); **P1**; **P3** (its thread waits for P2) | — |
| After N2.3 is merged | **A2**; **A4**'s reads of processes | A2 and N2.3, N2.4 or N2.6: all edit `agents/consumer.rs` and `agents/mod.rs`. A2 goes between two of them, never beside one |
| After A2, A3 | **P2**, then **P6**; **A4**'s orders | P2 and P6 share `chat/` |
| After A4, A5, A6 | **P5**, **P4**, **P7** (P7 after P5: it shows the manager with P5's parts) | — |
| Last | **Z**; **C3** at the cutover | — |

N2.4 (the Codex adapter) and N3 (Claude) are in the sidecar crate's `adapter/` and touch
nothing of N4's; they run beside every slice here. What they change for the page is 21.5's
second row turning real, checked again in Z or after it.

### 21.9 Decided here by the existing rules, and open for the user

**Decided, with the rule that decides it:**

1. The new page beside the old one in one package until the cutover (21.4): "no two
   mechanisms" is about the running system, and `next` already holds the new modules
   beside the old binary the same way.
2. No mock mode in the page; the demo is a profile of the generator: decision 141.
3. `inputs`, the output reads and `head` are built here and not in N2.5: the page is
   their first user and none of it is a harness's (code.md 4.1 rule 5).
4. A refusal carries a code, and the dictionaries its text, with the service's sentence
   when they have none: sections 11 and 12 ("a reason by its code").
5. Unread messages are ordered by channel and then `pos`, not by time across channels:
   README door 7.
6. The client reads nothing of the data directory and learns everything through three
   commands of the core: decision 140 ("only the window, the terminal and system
   abilities") and decision 143 (two packages that upgrade apart).
7. The page has no call into the client, and the terminal's shell gets nothing of
   workriver's in its environment: decisions 142 and 139 ("a plain login shell").
8. Closing the client stops neither the daemon nor an agent: a daemon's stop signals no
   child, and a window is less than a daemon.
9. The client is built for macOS in N4: decision 143 (a remote machine needs none).
10. `workriver status` and `workriver open` are not rows of the inventory: like signing
    in, they touch no domain object (permissions.md rule 10). `workriver serve` is L2.
11. "Held at an unconfirmed message" is not drawn in the first moments of every ordinary
    delivery: the line appears past a threshold, for display only (decision 87: no time
    settles anything). The threshold's value and the words are OPEN 4.

**OPEN, for the user** (one at a time; the recommendation first):

1. **裸链接用哪个库？** 推荐 linkify-it 6.1.0（MIT，+4.4 KB，33 个测试输入对 31 个）。另一个是 Autolinker
   4.1.5（+19.9 KB，对 32 个；多对的那个是带五层括号的路径）。两个都保留现在的中日文断句规则。（决定 136 只定了“和 N4
   一起做”，库是 manager 的提议。）
2. **客户端里的终端放在哪？** 推荐：窗口底部的一个面板，可收起、可拖高度，不在页面的三栏里。它需要 Tauri
   “一个窗口两个视图”的功能，这个功能还标着不稳定；C1 第一步先验证，不行就退成单独一个终端窗口。还是直接做成单独窗口？
3. **把“空闲时几乎不占 CPU”作为 N4 的验收项吗？**（manager 的提议，未确认。）推荐：要，阻断项。量法：页面上没有正在进行的东西，静置
   120 秒，取最后 10 秒，WebKit 里不超过单核的 1%（目标 0.5%）；浏览器页面和客户端窗口都量。现在的页面是 33%，空窗口是
   0.01%。
4. **agent 行上“可能卡住了”的橙色提示**（manager 的提议，未确认）：一条消息交给 agent 后超过 30 秒还没被确认才显示“卡在一条未确认的消息上
   N 分钟，可能卡住了”，旁边放“关闭”；30 秒以内不显示。只是显示，不自动处理。推荐：要，30 秒。
5. **“agent 需要你运行这条命令”怎么做？**（manager 的提议，未确认。）推荐 a：不加新的消息种类。agent 在 @你 的消息里把命令写成代码块，路径写全；
   每个代码块都有“复制”；这条要求写进 agent 的指南。b：加一种专门的卡片，进“需要你”，那是“需要你”的第四类。
6. **daemon 的内存只量不设门槛吗？**（manager 的计划，未确认。）推荐：是。量三个数：没有页面连着、连着一个页面静置 120 秒、跑完一遍操作之后，写进验收报告。
7. **客户端要不要用 Apple Developer ID 签名和公证？** 推荐：第一版不签，只在自己的 Mac 上用，文档里写明第一次打开要在系统设置里放行；要发给别人用时再办（需要你的
   Apple 开发者账号）。
