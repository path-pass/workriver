# next, revision 3.4: N4 in detail — the page

**Status: a design for confirmation. No implementation.** The main document is
[README.md](README.md). This file makes the page of N4 concrete: where every user action
lives, what the user sees in each of the five states, the cards, an agent's line and its
output, the machines, "needs you", what the page asks of the local API, how the page meets
[perf.md](perf.md), and what N4 does not do. It changes no fixed rule of the other files.
Where they leave the page's behaviour undecided, it says so in section 21 (OPEN, for the
user) or section 20 (reading questions, for the manager), and does not decide.

Inputs, in order of precedence where they disagree: the user's decisions (README 3.4) >
the fixed files ([inputs.md](inputs.md), [chat.md](chat.md) sections 1 to 8,
[permissions.md](permissions.md), [data.md](data.md)) > [sidecar.md](sidecar.md) and
[runtime.md](runtime.md) > README section 8 (direction) > this file.

Screens to look at: [page-mock/index.html](page-mock/index.html), a static picture of the
design (plain HTML and CSS, no script, made-up data, Chinese UI text, light and dark). It
shows the recommendation of every OPEN question; nothing in it is decided by being drawn.

Marks: **[one-way]** a choice later work builds on and could not undo without changing a
contract (section 19 collects them); **[two-way]** a name, a number, a placement; **OPEN
n** a question for the user (section 21).

## 1. In one page

- **Three columns** (OPEN 1): the sidebar (projects → intents), the main column (a project
  or an intent: its channel), and a side panel that opens beside it for what is looked at
  now and then (a thread, a task, an agent and its output). On a narrow screen one column
  at a time.
- **A project** shows its channel, with its intents in rank order beside it, its merge
  requests and its to-dos.
- **An intent** shows its header (number, title, state, machine), its workflow as a strip
  that folds (OPEN 2), and its channel.
- **Everything the user says is a message in a channel or a thread**, to at most one
  recipient. Every input (a message, a gate answer, an approval answer, an operation on an
  agent) shows one of five states, always in the same words, beside the thing itself.
- **Cards** are system messages drawn as cards: a gate, an approval, a model's question, a
  denial with "approve one retry", a delivery, a handoff, a merge request and its result.
  A card that needs the user is also under "needs you".
- **An agent** is a line wherever agents are listed: its name, role, state in words, what
  it really runs, and its two actions, "stop turn" and "close". Its output opens in the side
  panel: messages, tool calls with their diffs, requests, the turn's end.
- **The machines page** shows each machine, its harnesses, its processes and leftovers,
  its output files and who holds the page machine role.
- **The present page's look is kept** (OPEN 7): the dark sidebar, the river colours, the
  system font, the sizes and radii of [presentation.md](../ui/presentation.md). What is
  shown changes: no workspace, no unit, no terminal.

## 2. The present page: kept, changed, dropped

The present page is `frontend/web` ([DESIGN.md](../../../DESIGN.md), `docs/design/ui/`).
[code.md](code.md) section 4.4 gives N4's folders: `app/`, `api/`, `projects/`,
`intents/`, `chat/`, `agents/`, `code/`, `attachments/`, `machines/`, `session/`,
`content/`, `ui/`, `i18n/`.

| Present | In N4 | Why |
|---|---|---|
| `index.css` tokens, `theme.ts` (system, light, dark), the colour roles, type, space and shape of `presentation.md` | **Kept** as they are. One role changes meaning: orange (`--hold`, "an agent waits in its terminal") becomes "cannot be confirmed: look at it" (section 6.2) | No terminal; one colour for "the user should look" that is not violet's "the user must act" |
| `ui/primitives/` (shadcn on Radix: button, dialog, popover, select, tabs, tooltip, collapsible, sheet, …), `ui/Icon`, `ui/Tip`, `ui/CopyButton`, `ui/DraftField` | **Kept** | Material |
| `content/` (Markdown, Prose, Chips, the Mermaid diagram) | **Kept**; Mermaid loaded only when a message has a diagram | Messages are Markdown |
| `attachments/` (Thumbs, Viewer) | **Kept**, reading through R16 | A file belongs to its message |
| `i18n/` with English, Chinese, Japanese | **Kept**, all three in step (CLAUDE.md) | Rule |
| `lib/` (`useResize`, `storage`, `text-drafts`) | **Kept** | The side panel's width; drafts survive a reload |
| `session/` (sign-in) | **Kept** | Signing in is not a row (permissions.md rule 10) |
| `api/http.ts`, the page-load performance log (`api/initial-requests.ts`, `page-load-paths.txt`) | **Kept and re-pointed** to the new calls (perf.md section 5) | The mechanism stays |
| `conversations/Turns.tsx` (bubbles, the status line under a message), the input box | **Changed** into `chat/`: a channel and a thread, windowed with `react-virtuoso` (chat.md section 9), the @ picker in the existing `popover` | One mechanism for all conversation |
| `work/` (the graph's nodes and layout, a task's detail, findings, the gate's form, evidence) | **Changed** into `intents/`: lanes per line instead of a unit's graph; a gate's form kept | The model is project → intent → line → task |
| `planning/Rail.tsx` | **Changed** into `projects/` (the sidebar): project → intent; no workspace, no unit, no roadmap column of its own (a draft intent is in the list) | No workspace, no unit |
| `attention/` (Needs you, the notice sound) | **Changed**: gates, approvals and cards, messages to the user (OPEN 3); the sound stays only if OPEN 4 says so | New sources |
| `agents/Agents.tsx`, `agents/Mark.tsx` | **Changed**: the line of section 7, the agent's mark kept | New states |
| `machines/Machines.tsx`, `Settings.tsx` | **Changed**: section 9's machine page; settings keep theme and language | New content |
| `code/` (FileDiff, diff2html) | **Kept** for a line's or a commit's diff (R17) and a tool call's diff | |
| `code/CodeLayer.tsx` (the file tree of a unit's code) | **Not in N4** | No unit; R17 gives a diff, not a tree |
| `agents/TerminalView.tsx`, `agents/Gate.tsx` (an agent's terminal screen), `@xterm/xterm` | **Dropped** | No terminal |
| `workspace/`, `planning/Seat`, `StartManager`, `Templates`, `Sort`, `Merge`, `Close`, `IntentHistory`, `attention/Backlog`, `commands/Run`, `dashboard/` | **Dropped** | No workspace, no seat, no template, no roadmap merge, no command run as the user, no dashboard in the model |
| `mock/demo.json` | **Replaced** by sample data of the new model | Sample data is content |

## 3. The page's map

### 3.1 Columns

| Column | Holds | Width |
|---|---|---|
| Sidebar | Product name; "needs you" with its count; projects, each with its intents (section 4); "machines"; settings | 200 to 480 px, 248 by default, dragged as today; folds (⌘B / Ctrl+B) |
| Main | A project (section 5) or an intent (section 6), or "needs you" (section 8), or the machines page (section 9) | The rest |
| Side panel | One of: a thread (section 6.4), a task (section 6.5), an agent and its output (section 7). Opened by a click, closed by Esc or its ×. Its width is dragged and remembered | 360 to 720 px, 440 by default |

Below 1100 px the side panel covers the main column instead of standing beside it; below
720 px one column at a time (section 15). **This is OPEN 1.**

### 3.2 Addresses **[one-way]**

An address names the object by its id, so a link survives a supersede (the new intent has
a new id) and names exactly what was looked at. Display numbers are only shown.

| Address | Shows |
|---|---|
| `/` | The last place the user was on, else the first project |
| `/p/<project id>` | A project |
| `/p/<project id>/i/<intent id>` | An intent |
| `…?thread=<message id>` | That thread open in the side panel |
| `…?task=<task id>` | That task open in the side panel |
| `…?agent=<agent id>` | That agent and its output in the side panel |
| `…#m-<message id>` | The channel scrolled to that message (a jump, section 6.3) |
| `/needs` | "needs you" |
| `/machines`, `/machines/<machine id>` | The machines page |

An address of an intent that was superseded shows that attempt, marked "earlier attempt,
abandoned", with a link to the present one. An address of something the reader may not
see, or that is not here, shows "not here" and nothing of it (an id carries no right,
permissions.md rule 4).

## 4. The sidebar (R1)

- At the top: "needs you" with its count (the violet mark), section 8.
- Each open project is a section: its title, a quiet line with its manager's state (the
  crown, then working, idle, starting, stopped with why, closed), and its intents.
- **An intent's row** (README section 8): display number in mono, title cut to one line,
  then one quiet line: its machine and its state in words, from README 5.2's table, the
  first that holds. "Needs you" stands out: the row is violet, sorts first within its
  project, and carries the unread count. An abandoned intent with agents still to close
  shows "closing N agents" until N is zero.
- Order: within a project, "needs you" first, then by rank. Drafts are in the list (their
  state says "draft").
- **Ended intents** (done, abandoned) are behind "ended (N)" at the end of the project,
  folded, read in pages.
- **A superseded number is one row**: the present attempt. Its earlier attempts are inside
  it: a small "earlier attempts (1)" under the row when it is open, each "earlier attempt,
  abandoned" with a link (decision 81). A split has its own number and row.
- At the bottom: "machines" (a dot: amber when a machine is offline or its versions
  differ, otherwise none) and "settings".
- The sidebar is windowed (perf.md 3.2) and has search by number and title over the
  intents it holds (a filter of what is loaded; there is no message search, chat.md
  section 8).

## 5. A project

The main column of a project: its header, then two parts side by side on a wide screen,
stacked on a narrow one.

- **Header**: title, its manager's line (section 7), "settings" (W2, W3, W4, W5),
  "copy id".
- **The project channel** (left, wider): the channel of section 6.3; its owner is the
  manager, so the input box says "to the manager" when nothing is picked.
- **Beside it, a tabbed panel**: "intents", "merges", "to-dos".
  - **Intents**: in rank order, each row as in the sidebar plus its goal's first line.
    Drag a row, or Alt+↑/↓ on it, to rank (W11). "New intent" (W8): title, goal, the
    teamlead's harness and model (W10). A row's menu: edit (W9), delegate to a machine
    (W12, draft only: a select of the registered, active machines), start again (W13),
    abandon (W14), supersede (W15), split (W16), done (W17). Each is offered only in the
    state its row allows; a refused one shows the refusal's words in the dialog.
  - **Merges**: the project's merge requests across its repositories, newest first, in
    pages: each with its repository, intent, branch, candidate commit, the reviews of that
    commit, the findings by state, and its result (section 6.6). **No order of a queue and
    no mark of a turn** (decision 74).
  - **To-dos** (R21): open first, each with "done" (W18), and "add" (W18).
- **Project settings** (a dialog): title; the manager's harness and model; the teamlead's
  default harness and model; the approval mode, ask or auto (W2); the repositories, each
  with name, source and its machine for a local path (W3: add, edit the source, remove; the
  name is not changed after); a per-machine approval mode (W4); "archive" (W5, asked once).
- **The manager stopped**: its line says why (`start_error`) and offers "start again"
  (W6). After a failed launch it stays so until the user starts it (decision 76).

## 6. An intent

### 6.1 Header

Number and title (the title edits in place, W9); the state in words (README 5.2) with its
reason where it has one (`team.fail_reason`, "closed by you"); its machine with that
machine's connection (online, offline since 14:02, versions differ); the teamlead's line
(section 7); the menu of section 5's intent row; "copy id". A superseding intent says
"supersedes an earlier attempt" with a link; a split says "split from #12".

Actions that depend on the state, offered in the header where they apply:

| The state shown | Offered |
|---|---|
| Draft | "delegate to a machine" (W12); the teamlead's model (W10) |
| Start failed | the reason, "start again" (W13) |
| Teamlead closed | by whom; "start again" (W13; when the user closed it, only the user) |
| Stuck | the reason; "start again" only when the teamlead is `stopped` (W13) |
| Finished, with the manager | "mark done" (W17) |
| Delegated, any | "abandon" (W14), "supersede" (W15), "split" (W16), in the menu |

### 6.2 The workflow strip

Under the header, a strip that folds (OPEN 2), its height dragged and remembered per
intent; folded, it is one line: lines open, tasks by state ("3 doing · 1 gate waiting ·
12 delivered").

- **A lane per line**, each with its repository and branch, its state (open, closed,
  dropped) and, at its end, its merge requests with their results. Tasks are nodes along
  the lane in dependency order (the present shapes: square for implementing, a pill for a
  review, a double frame for a gate; the river colours for state). A task with no line sits
  on a lane "no line".
- A click on a node opens the task in the side panel (section 6.5). A gate waiting is
  violet and also under "needs you".
- The large intent (120 lines, 1,500 tasks) is laid out off the main thread; a placeholder
  shows until then (perf.md item 16).

### 6.3 The channel

The main part of a project's or an intent's view. One list, newest at the bottom.

- **Messages** are windowed (`react-virtuoso` 4.18.24, chat.md section 9) and read in
  pages of 50 (perf.md 3.1). Scrolling up reads the page before; a jump (to an unread
  message, to a message from "needs you") reads around it and then both ways.
- **A message**: the author's mark and name (an agent: its name and role; the user: "you";
  the system: no mark, a quieter line), its time, its recipient as a chip when it has one
  ("→ teamlead", "→ worker-3", "→ you"), its text as Markdown, its attachments, its state
  line (section 6.7) and "reply in thread" with the number of replies.
- **A long message** (over 4 KB) shows its beginning, at most 12 lines or 1,200
  characters, and "show all", which reads it whole (perf.md 3.4).
- **A system message** is drawn as a card by its record (section 10): a task made (the
  root of the task's thread), a delivery, a handoff, a gate, an approval, a merge request
  and its result, an agent stopped, closed, restarted or waiting for quota, a reminder, an
  intent abandoned or superseded.
- **The unplaced tail**: what the user wrote in an intent channel that the team's machine
  has not placed yet stays at the end, in the order written, with "not placed yet: B
  offline" (chat.md 3.1).
- **New messages** arrive at the bottom. If the user is at the bottom the list follows; if
  not, a "N new" button at the bottom jumps down.
- **The input box** at the bottom (section 6.8).
- **An intent channel before delegation** has no input box: "the channel opens when the
  intent is delegated" (chat.md 3.1). An ended intent's channel is read only.

### 6.4 A thread

Opens in the side panel: the root at the top, its replies flat under it, windowed and read
in pages as a channel, its own input box. A task's thread has the task's title and state
at the top and "open the task". The input box in a thread sends to the channel's owner by
default (the teamlead in an intent's channel).

### 6.5 A task

Opens in the side panel: number, kind, title, state, its line, its agent's line (section 7),
what it was started with and what the harness reported it ran ("not reported" when
nothing), its dependencies, its text, the delivery note **whole** (perf.md 3.4), evidence,
findings with their state and decision, for a review the commit it reviewed, the line's
diff ("show the diff", R17, read when asked), and its thread below. A gate shows its form
(section 10.2). A blind review names the worker made for it, and after the delivery says
"delivered; kept for questions until its teamlead closes it" (README section 8).

### 6.6 Merge requests

A merge request is a card in the intent channel and an entry under the project's "merges".
It shows, as recorded (README 5.6): repository, branch, the candidate commit, the line's
review tasks whose `reviewed_sha` is that commit ("no review of this commit" when none),
the line's findings by state (open, accepted and not handled, rejected, deferred), what the
implementation and each review were started with and ran, and its result: "merged
<commit> (fast-forward / merge commit / other)" or "failed: <note>", or "withdrawn".
"Reviews not available" when the line is not in this copy, never "no review". **Never an
order, a place in a queue, "your turn", "sent back" or "without a turn"** (decision 74).
The user has no merge action on the page (W19 to W21 are not offered, the same as the
command line).

### 6.7 A message's state line

Under the user's own message, one short line in a quiet colour, the words of section 11.
Under an agent's or the system's message, the delivery state only to someone it names
("→ worker-3: delivered"). A message with no recipient has no state line.

### 6.8 The input box

- A text area (Markdown; Enter sends, Shift+Enter is a new line), "attach" (W32), and
  the recipient picker: "@" in the text or the chip before the box opens the existing
  popover with the people of this place: the user is not in it; the manager, the teamlead,
  the workers of the intent, each with their state. **One recipient at most**; picking a
  second replaces the first. With none picked the chip says who gets it: "to the manager"
  (project channel), "to the teamlead" (an intent channel or its threads) (chat.md 2).
- A recipient that cannot take it is shown in the picker, greyed, with why: "closed",
  "not visible to it: it sees only its review's thread" for a blind worker outside its
  thread. Picking it is still allowed only where the rules allow the post (W22); the
  refusal then shows the reason.
- The draft is kept across a reload (`text-drafts`), per place.
- Sending draws the message at once as "not delivered" (perf.md item 6).

## 7. Agents

### 7.1 An agent's line

Wherever agents are listed (the project's manager, an intent's teamlead and workers, a
task's agent, the side panel): the agent's mark (as today), its name, its role (manager,
teamlead, worker, blind worker), its state in words, and on hover or focus its harness,
model asked and what it really runs (`runs_model`, `runs_version`; "not reported"), its
generation, since when it is in its state. A click opens it in the side panel. "copy id".

**The states and what the line says** (data.md `agent.state` and sidecar.md 2.6, 2.7):

| State, or situation | The line | Colour | Actions |
|---|---|---|---|
| `starting` | "starting" | amber | close |
| `starting`, found after a daemon restart and past the launch deadline with no child of this daemon | "starting: it did not come up", with its processes | orange | close; after an accepted close, "end its processes" |
| `idle` | "idle since 14:02" | neutral | close |
| `working` | "working, turn 7" | amber | stop turn; close |
| `blocked` | "waiting for you" (an approval or question is open) | violet | stop turn; close |
| `waiting_quota` | "waiting for quota until 18:00" / "waiting for quota, last seen 17:12" (no time given, or passed) | neutral | close |
| `lost` | "not heard from since 14:02" | orange | close |
| `lost`, no binding for 45 s while its lock is held (sidecar.md 2.6 case 1) | "its sidecar does not answer", with its processes | orange | close; after an accepted close, "end its processes" |
| `lost`, the sidecar gone and its harness still running (case 2) | "its sidecar is gone; its harness process is still running" | orange | close; after an accepted close, "end its processes" |
| `stopped` | "stopped: <why>" (`start_error`, or the harness's end) | neutral | a manager: "start again" (W6); a teamlead: "start again" (W13); a worker: none for the user (OPEN 6); close |
| A close accepted, its outcome owed | "closing…" (also while the row already says `closed`) | amber | none |
| `closed` | "closed by you / by the teamlead / by workriver" | neutral | a manager or teamlead the user closed: "start again" (W6 / W13); a teamlead closed by others: "start again" (W13) |
| `closed`, the close `failed` with processes alive | "closed; 2 processes are still running" with the list | orange | "end these processes" (W30) |
| A recovered generation with leftovers of the run before | "3 processes of its previous run are still running" under its state | orange | "end these processes" (W30) |

- **Close while starting** (decision 86): Close is not disabled. After the user confirms,
  the line says "closing…: it closes as soon as it has started", and the receipt's state
  shows beside it (section 11). A launch that then fails settles the close: "closed".
- **Stop turn** asks nothing (README section 8). It names the turn the line showed. A
  stop that found nothing to stop says "nothing to stop: the turn had ended".
- **Close** asks once: "Close worker-3? Its turn is stopped and its processes are ended.
  Only you or its teamlead can start it again." (a manager or teamlead the user closed is
  started again only by the user). Then the line shows the receipt.
- **End its processes** (decision 95, sidecar.md 6.4): offered only beside an accepted
  close that cannot complete. It lists the processes the read found (pid, started, command,
  how it is tied) and asks once. It is a sweep (W30) with that list. **What stays after
  it**: the agent is `closed` and stays so; its line shows "start again" for a manager or
  a teamlead, as for any agent the user closed; it is not recovered by itself.
- **A blind worker** is marked "blind" wherever it is listed, with "made for review #7";
  after its delivery: "delivered; kept for questions until its teamlead closes it".

### 7.2 An agent's place and output (R12, R13)

The side panel's agent view:

- **Top**: the line of 7.1 with its actions; its task (a link) or "no task"; its place
  (the thread or channel it posts in); "copy id".
- **Its processes** (R19, read when the view opens and by "read again", never polled):
  pid, started, command name, how found (marker, second marker); and "N processes of its
  previous run are still running" when there are.
- **Its output**, below, windowed, read from the end in pages (at most 500 rows or 4 MiB,
  sidecar.md 7), older pages on scrolling up, new rows live while the view is open (the
  `head` notice; perf.md item 14):

  | Row kind | Drawn as |
  |---|---|
  | `prompt` | "prompt" with its text folded to its first lines, and the message it came from (a link) |
  | `message`, `delta` | The agent's text as Markdown; deltas of one item joined into one block that grows |
  | `reasoning` | "thinking", folded |
  | `tool` | One block per item: its kind (command, file, MCP, web, other), its title, `started` → `completed` with the exit code; the command and cwd; the output folded to 12 lines with "show all"; a file change's diff drawn by diff2html, or as raw text when it cannot be drawn (the user's decision of 2026-11-29); a running command shows "running for 1 min 20 s" |
  | `request`, `settled` | A small card: the request's kind and summary, its state, a link to the card in its thread |
  | `turn` | A divider: "turn 7 started" / "turn 7 ended: finished / interrupted (stopped by you)", the turn's usage when given, and the turn's aggregate diff when given ("show the turn's diff") |
  | `quota` | "quota used up until 18:00" |
  | `notice` | A quiet line, a warning in amber where `level` says so |
  | `compacted` | "the harness compacted its context" |
  | `stopped`, `closed`, `launch`, `state` | A quiet line each ("started codex 0.172.0, session resumed") |
  | `other` | "a frame workriver has no kind for", folded, its content as text |
  | `frame` | Not drawn |

- **"The harness's own frame"** on a row (decision 98): reads that row's `raw` and shows it
  as text, folded. A delta row has none (decision 99).
- **Find in the output** is not in N4 (section 18).

## 8. Needs you

In the sidebar's top row with its count, and a view of its own (`/needs`). Its sources and
what each row offers:

| Group | A row is | A click | The row offers |
|---|---|---|---|
| Gates | A gate `waiting`: its title, intent, line, since when | Opens the task in the side panel | The gate's form (pass, fail with text) |
| Approvals | An approval `pending`, any kind: command, file, permissions, question, denied; its agent, intent, since when; a denied card's time left | Opens its thread in the side panel at the card | The card itself (section 10) |
| Messages to you | A message to the user, unread: its first line, author, place | Opens its place at the message | "mark read" |
| **Problems only you can resolve** (OPEN 3) | A manager stopped after a failed launch; an agent whose sidecar does not answer; a close that left processes running; a message that cannot be confirmed; leftovers on a machine | Opens the agent, the message or the machine | The action named in section 7 or 11 |

- Rows sort by group, then oldest first. The violet count (in the sidebar and the tab's
  title) is gates + approvals + unread messages. Problems (OPEN 3), if listed, have a
  quiet count of their own and do not add to the violet one.
- A row leaves the list when its source settles: the gate answered, the approval settled
  (a denied card also by its time limit), the message read.
- Sound and a desktop notification on a new row: OPEN 4.

## 9. The machines page

`/machines`: one card per machine (R3), the page machine first.

- **Header of the page**: "page machine: <name>, number 4" (the `hub` row in force) and,
  when this machine has seen a dispute, "two machines claim number 4" in orange. The
  emergency and `--keep` are the command line's (L3, L4), not the page's: the page says
  so in one line under the header.
- **A machine's card**: name; "this machine" or "page machine"; its version, marked "differs
  from the page machine's: not synced" when it does; its connection (online; offline since;
  the last sync) and each stream's sync state with the last error (`sync_state`); "detect
  again" (W33); "remove" (W7, asked once); "copy id".
- **Its harnesses**, one row each: the executable and its version; the last version that
  passed the behaviour test, "not tested", or the failure's summary; the quota as last seen
  ("used up until 18:00", "last seen 17:12"); "run the behaviour test" (W34; it uses real
  quota, said in its confirm).
- **Each project's approval mode there**, when it differs from the project's (W4).
- **Load** (R20): CPU, memory, the agents' memory; read when the card opens and every 15 s
  while it is visible ([two-way]).
- **Processes** (R19), read when the card opens and by "read again", never polled
  (sidecar.md 6.3), in two groups:
  - **Agents' processes**: grouped by agent (the agent's line, then pid, started, command,
    "found by the second marker" where so).
  - **Leftovers**: whose marker names an agent that is not there, a generation its row has
    left, or a generation that is stopped or closed; each with pid, started, command, the
    agent and generation it names, how it was found. Select one or all, "end" (W30, asked
    once, with the list). Each then shows ended, still alive, or could not be checked.
  - Under the list, one plain sentence, always (decision 97, sidecar.md 6.3): "A process
    whose environment the system does not show is not listed here. Anything else an agent
    left running can be ended by hand or by restarting the machine."
- **Output files**: each agent's file size (with its `-wal`), the total, and a warning
  above 10 GiB (sidecar.md 7). Nothing is deleted from the page.
- **Add a machine** (W7) at the end: its name. How this machine reaches it is the command
  line's (`machine route`, L1), and the pairing itself is N5's (section 18).
- **Repair** (W35): on a stream whose sync stopped, "send it whole again", asked once. The
  exchange it starts is N5's (section 18).

## 10. Cards

A card is a system message drawn by its record. It stands in its place (chat.md 7) and, if
the user must act, under "needs you". **Answering on the card in either place is the same
input.** Every card shows its id ("copy id") and, once answered, the answer's state line
(section 11).

### 10.1 Records that are only shown

| Record | The card |
|---|---|
| A task made (a thread's root) | "#12 implement: <title>", its line, its agent or "not assigned", the task's state now |
| A delivery | "#12 delivered by worker-3", the note's beginning (whole in the task), for a review the findings' count and the commit |
| A finding | Its level, text, state and the teamlead's decision |
| A line's handoff, the team's handoff | "Line 2 closed" / "The team finished": the handoff text, its beginning in the channel, whole on "show all" |
| A merge request, a result | Section 6.6 |
| An agent stopped, closed, restarted, waiting for quota | One line; for closed with processes left, the list |
| A reminder | One line, to whom |
| An intent abandoned or superseded | One line, with the link to the successor |

### 10.2 A gate (W26)

The gate's title and text; "pass" and "fail" (fail needs a reason). The answer carries
text only (inputs.md 2.2); a file goes into the thread as a message. After an answer: the
answer, and its state line. A gate
whose predecessor was dropped says so ("its predecessor was dropped; its teamlead deals
with it") and is still answerable.

### 10.3 An approval (W27): command, file, permissions

- **Head**: "worker-3 asks to run a command" / "to change a file" / "for permissions",
  its intent and task, since when, and "waiting for you" in violet.
- **Body**: the summary (the command and its cwd; the file and its diff, drawn, or as raw
  text when the renderer cannot draw it; the permissions asked); the reason when given
  (`why`); "show the whole request" reads it (R11) and shows it as text.
- **Options**: exactly those the harness offered, in its order, each a button with the
  page's own words for workriver's id (accept, accept for this session, decline, cancel,
  amend the exec policy, amend the network rule, grant for this turn, grant for this
  session, deny), and for an id `other:<n>` the harness's own label as it came. The
  payload of an amendment is shown under its button as it came.
- **After a click**: the buttons are replaced by the chosen answer and its state line. The
  card stays open ("in progress") until the answer is confirmed; then "answered: accept"
  and the card closes (folds to one line). An answer that did not take effect shows its
  reason; the card reopens its buttons when the request is still pending.
- **Settled without the user** ("the harness withdrew the request", "the agent restarted
  and the request ended with it"): one line, folded.

### 10.4 A model's question (W27, kind `question`)

- A flat form (sidecar.md 5.5): each question its header, its text, its choices as radio
  buttons (one answer) and, when `other` is allowed, a text field "another answer".
  "Send" once all are answered.
- After sending: the answers, and the state line. Until N2.4 shows which frames establish
  that an answer was taken, the state stays "in progress" and ends where the rules end it
  (section 20, note 3).
- **A question marked secret is refused** by the adapter and has no card: the agent's
  place gets a notice "the agent asked for something workriver cannot show: a secret
  question", and nothing appears under "needs you" (decision 91).
- An MCP server's form is refused the same way, with its own notice.

### 10.5 A denial by the automatic review: "approve one retry" (W27, kind `denied`)

- **Head**: "Codex's automatic review denied a command", the agent, since when.
- **Body**: the command, its cwd, the reviewer's rationale ("no reason given" when empty).
  One sentence: "Approving lets the agent try once more. The original command stays
  declined; a retry is reviewed again and may be denied again."
- **One button**: "approve one retry", and the time left: "ends in 0:42", counting down to
  `expires`. The page's countdown is for display only: the sidecar's timer decides
  (sidecar.md 5.5).
- **After the click**: "submitted…" (in progress), then "retry approval submitted; the
  agent sees it at its next step; the retry is reviewed again". **"Submitted" means
  Codex took the consent and nothing more**: it is not "it ran". The card does not show
  what came of the retry; the retry, if any, is a new command in the agent's output
  (decision 92's stated limit).
- **Expired unanswered**: "not approved in time: recorded as declined", folded, and it
  leaves "needs you". The button is gone; a click that crossed the limit shows "this offer
  had ended; nothing was sent".
- **An error reply**: "Codex did not take the approval; nothing was recorded".
- The card holds nothing: the agent's line does not say "waiting for you" for it.
- **A review that timed out** (90 s) is a notice in the agent's place, no card.

## 11. The five states, for every input

What the page shows is one of five (inputs.md 1.2), computed by the service from the input
and its receipt (R24) and drawn the same everywhere: under the message, on the card, on the
agent's line, in the machines page's list.

| State | Look | Words (English; the Chinese is in the mock) |
|---|---|---|
| Not delivered | Neutral, a hollow dot | "not delivered", with why when known: "<machine> offline", "busy" |
| In progress | Amber, a moving dot (still under "reduce motion"), and how long: "in progress, 3 min" | "in progress" |
| Took effect | Water | The result's words, by kind (below) |
| Did not take effect | Neutral, the reason | "did not take effect: <reason>" |
| Cannot be confirmed | Orange, the reason, and what to do | "cannot be confirmed: <reason>", Resend where allowed |

**The result's words, by kind**

| Kind | Took effect |
|---|---|
| Message | "delivered" while that turn runs; then nothing (`answered`, `ended`); "read, not answered" (`not_answered`) |
| Gate answer | "answered: pass" / "answered: fail" |
| Approval answer | "answered: <option>"; a denied card: "retry approval submitted…" (10.5) |
| Stop turn | "stopped" / "nothing to stop: the turn had ended" |
| Close | "closed" / "closed; N processes are still running", with the list and "end these processes" |
| Sweep | Per process: "ended" / "still running" / "could not be checked: not signalled" |

**The reasons** (inputs.md 1.2), one sentence each from the dictionaries:

| Code | Words |
|---|---|
| `no_target` | "it is not there" |
| `agent_closed` | "the agent is closed" (and "write to someone else") |
| `agent_restarted` | "the agent restarted since; look at it as it is now" |
| `intent_abandoned` | "the intent is abandoned" |
| `voided` | "voided" (the message struck through) |
| `already_answered` | "answered by another answer" |
| `not_waiting` | "the gate is not waiting" |
| `misfit` | "the answer does not fit the request" (the card's buttons come back) |
| `not_visible` | "not visible to it: it sees only its review's thread" |
| `request_ended` (not accepted) | "the harness withdrew the request" / "the agent restarted and the request ended with it" |
| `not_issued` | "it did not reach the agent" |
| `request_ended` (unconfirmed) | "the agent restarted and the request ended with it" |
| `no_echo` | "could not confirm" (and "look at the agent's output") |
| `agent_gone` | "could not confirm: the agent went away" (and "look at the recovered agent's output") |

A `denied` card's sentences are chosen by its kind (inputs.md 2.3, sidecar.md 5.5's table).

**Void** (W25; inputs.md 1.5). Offered only while the input is "not delivered": a quiet
"void" on the message, the answer or the operation. After the click: "void requested"
until the receipt says which: "voided" (struck through) or "void came too late: it was
already taken up", then its own state.

**Resend** (W31; decision 71). Offered on the user's own message whose delivery ended
"cannot be confirmed" (`no_echo`, `agent_gone`) or "did not take effect: it did not reach
the agent" (`not_issued`), and that has not been resent. The button says "resend", and the
confirm says "This sends the same text again as a new message. If the first one did reach
the agent, it gets it twice." The new message is drawn under the original with
"resent from 14:02" (a link) and its own state; the original keeps its state and says
"resent". The resend may in turn be resent when it qualifies. An agent's or the system's
message never shows it.

## 12. Every user action

Every user row of [permissions.md](permissions.md) and every input of
[inputs.md](inputs.md). "Asks" is a confirm before it is sent. "States" says whether the
five states of section 11 apply (the four kinds of input) or the refusal is shown in place
(a write that is not an input: its answer comes back at once).

| Row | Action | Where on the page | Asks | States |
|---|---|---|---|---|
| W1 | Add a project | Sidebar, "+ project" (title, the first repository, the manager's harness) | — | In place |
| W2 | Edit a project | Project settings | — | In place |
| W3 | Add, edit, remove a repository | Project settings, repositories | remove: once | In place; "a line is open in it" as the refusal |
| W4 | A project's approval mode on a machine | Project settings; the machines page | — | In place |
| W5 | Archive a project | Project settings | once | In place |
| W6 | Start the manager again | The manager's line, when stopped or closed | — | In place; then the line's state |
| W7 | Register, remove a machine | Machines page | remove: once | In place |
| W8 | New intent | Project, "intents" tab; sidebar "+" on a project | — | In place |
| W9 | Edit an intent | Intent header (title in place; goal and note in a dialog) | — | In place |
| W10 | The teamlead's harness and model | Intent header, draft only | — | In place |
| W11 | Rank | Drag or Alt+↑/↓ in the project's intents | — | In place |
| W12 | Delegate | Intent header, draft: pick a machine | once ("the channel opens; the team starts there") | In place |
| W13 | Start the team again | Intent header and the teamlead's line, in the states README 5.2 allows | — | In place |
| W14 | Abandon | Intent menu | once | In place |
| W15 | Supersede | Intent menu: the new title, goal, machine | once | In place |
| W16 | Split | Intent menu: the new intent's title and goal | — | In place |
| W17 | Mark done | Intent header, "finished, with the manager" | — | In place; the refusal names the condition not met |
| W18 | Add a to-do, mark done | Project, "to-dos" tab | — | In place |
| W19–W21 | Queue, turn, return | **Not on the page** (decision 74) | | |
| W22 | Post | Any input box | — | **Five states** (message) |
| W24 | Mark read | Automatic (OPEN 5) and "mark read" in "needs you" | — | — |
| W25 | Void | On an input that is "not delivered" | — | "void requested", then the receipt |
| W26 | Answer a gate | The gate's card; the task; "needs you" | fail: a reason is required | **Five states** (gate answer) |
| W27 | Answer an approval, a question, a denied card | The card; "needs you" | — | **Five states** (approval answer) |
| W28 | Stop a turn | An agent's line, while working or blocked | — | **Five states** (operation) |
| W29 | Close an agent | An agent's line, in every state but closing and closed | once | **Five states** (operation) |
| W30 | End processes | Machines page leftovers; an agent's "end its processes" and "end these processes" | once, with the list | **Five states**, per process |
| W31 | Resend | Under the user's message, when eligible | once | A new message, five states |
| W32 | Attach | The input box | — | With its message |
| W33 | Detect again | Machines page, a machine | — | In place; the harness rows change |
| W34 | Behaviour test | Machines page, a harness | once ("uses real quota") | In place; then its result |
| W35 | Repair a stream | Machines page, a stopped stream | once | In place; the exchange is N5's |
| L1–L5 | Route, serve, emergency, keep, detect here | **Command line only**; the page shows the result (who holds the role, the dispute) | | |
| R1–R24 | The reads | Sections 4 to 9 | | |

The user's rows that agents also have (W8 to W18) are the same actions; the page never
offers what the inventory does not give the user: T-rows (a teamlead's `task assign`,
`agent start`, `agent resume`, `finding decide`, `merge request` …) are not on the page.
The user asks the teamlead in its channel.

## 13. Empty, loading, offline, error

| Situation | What the page shows |
|---|---|
| No project | The main column: "Add your first project" with the form of W1 and the command line beside it (`workriver project add …`, copyable) |
| A project with no intent | Its channel (the manager is there) and "no intents yet: tell the manager what you want, or add one" |
| A channel with no message | "No messages yet" under the input box's place |
| An intent not delegated | Section 6.3 |
| Loading a view | The frame of the view at once (header, the input box) and a quiet placeholder where the list will be; never a spinner over the whole page. A list keeps what it shows while it reads again |
| Loading a page of history | A thin line at the top of the list; the anchor holds (perf.md item 11) |
| The workflow strip of a large intent | Its lanes' names and a placeholder until laid out (perf.md item 16) |
| The service cannot be reached (the change stream dropped) | A bar at the top: "connection to workriver lost; trying again" and the time of the last change seen. The page keeps what it shows, input boxes stay usable and keep their drafts, sending is held with "not sent yet" until back. Then every open view reads again |
| The page machine changed under the page (a read refused: another number or machine) | "The page machine changed; reloading", then the page reloads (chat.md 3.3) |
| This machine is not serving (its page service stopped, or it saw a higher page machine) | The page cannot load; the sign-in page says "this machine does not serve the page now: page machine is <name>" when known |
| A machine offline | Its intents' rows say "offline since 14:02" (README 5.2), its inputs "not delivered: <machine> offline" |
| A refusal of a write | In place, in the dialog or under the control, in the service's words from the dictionaries; the reason code is kept for a bug report ("copy details") |
| An error of a read | In place of what it would have filled: "could not read: <words>" and "try again". Never an empty list in its place, never a zero (a failed read is never replaced by a value) |
| Not here | An address or a link to an object not here: "not here" (section 3.2) |

## 14. The page's text

- Every string goes through the dictionaries in `i18n/`: English, Chinese, Japanese, in
  step. No literal in a component.
- **Words chosen by kind**: an option's text by its workriver id (sidecar.md 3.3); a
  `denied` card's outcome sentences by the request's kind (inputs.md 2.3); a reason by its
  code.
- **What is not translated**: the harness's own words (an option `other:<n>`'s label, a
  `notice`, a rationale, a raw frame), a command, a path, an id, a commit. They show as they
  came, in mono where they are code.
- Times: relative under a day ("3 min", "14:02"), then the date; the full time on hover.
- Layout holds in all three languages: English labels are longer, Chinese and Japanese
  denser (DESIGN.md).

## 15. Keyboard, narrow width, accessibility

**Keyboard**

| Key | Does |
|---|---|
| ⌘K / Ctrl+K | Go to: projects and intents by number and title |
| ⌘B / Ctrl+B | Fold the sidebar |
| G then N / G then M | Needs you / machines |
| Alt+↑ / Alt+↓ | In the sidebar: the previous / next intent; on a ranked row: move it |
| Esc | Close the side panel, a popover, a dialog |
| ↑ in an empty input box | Scroll the list up one page |
| Enter / Shift+Enter | Send / new line |
| J / K in a list | Next / previous message; R opens its thread |

Focus is visible (the violet ring, presentation.md). Every action is a button with a
name; the state line is text, not only a colour; the moving dot of "in progress" is still
under "reduce motion". A card's buttons are reached by Tab in the harness's order.

**Narrow width**

| Width | Layout |
|---|---|
| ≥ 1100 px | Three columns |
| 720 to 1100 px | Two columns; the side panel covers the main column, with a back arrow |
| < 720 px | One column. The top bar: the menu (the sidebar as a sheet), the place's name, "needs you" with its count. The side panel is a full screen with a back arrow. The workflow strip is folded by default. Cards' buttons wrap whole |

## 16. What the page asks of the local API

The API is not built yet. This is its requirement list, for the slice that builds the
local API and for N4. Every read is authorized as its R-row; every write as its W-row.
**Every read and mark-read of chat carries the page machine the page was loaded under,
number and machine** (chat.md 3.3) **[one-way]**; a refusal makes the page reload.

### 16.1 Reads

| Call | R-row | Returns | Bound |
|---|---|---|---|
| `GET /api/session` | — | The user, the page machine (number, machine, name), this machine, versions | — |
| `GET /api/sidebar` | R1, R15 | Open projects with their manager's line; each project's intents under way (draft, delegated) in rank order, each with number, title, machine, the state of README 5.2 computed, needs-you count, unread count; the count of ended intents; "needs you"'s total | Intents under way read through `intent(project_id, rank)`; paged by 4.6 at 200 |
| `GET /api/projects/{id}/intents?state=ended&after=` | R4 | Ended intents, paged | 50 |
| `GET /api/projects/{id}` | R2, R2a | The project, its repositories, its manager's line | — |
| `GET /api/projects/{id}/todos?after=` | R21 | To-dos, open first | 50 |
| `GET /api/projects/{id}/merges?after=` | R9 | The project's merge requests, newest first, each as section 6.6 shows it. **No order and no turn in the answer** (decision 74) | 50 |
| `GET /api/intents/{id}` | R4, R5, R6 | The intent row, its team row (by its machine), its lines with their merge requests and results, the teamlead's line, the earlier attempts (supersede) | Lines: all (120 in the large intent) |
| `GET /api/intents/{id}/tasks?after=` | R7 | Tasks for the workflow: id, number, line, kind, state, agent, blind, dependencies, title | 500 a page; the strip draws when all pages are in |
| `GET /api/tasks/{id}` | R7, R8 | The task as section 6.5 shows it; the delivery note whole; evidence; findings | Findings paged at 200 |
| `GET /api/chat?place=&before=&after=&around=&limit=&hub=` | R14 | A page of messages (chat.md 4 `read`), each with its author, recipient, a long text's beginning, attachments' rows, its record (for a card: the record's fields the card needs), its reply count, and **its delivery state as one of the five, with the reason, the resend's eligibility and `resend_of`, and the void request** | 50 by default, clamped 1..200; a cursor both ways; a page says which are unplaced and whether more remain |
| `GET /api/messages/{id}` | R14 | One message whole (`full`) | — |
| `GET /api/messages?ids=` | R14 | Beginnings (chat.md `beginnings`), for the delivery notes of a page of tasks | 200 ids |
| `GET /api/unread` | R15 | Per channel and thread, the count | — |
| `GET /api/needs?after=` | R1, R10, R15, R24 | "needs you" (section 8), its groups | 100 a page |
| `GET /api/inputs/{id}` | R24 | A gate answer, an approval answer or an operation with its receipt as the five states | — |
| `GET /api/approvals/{id}` | R10 | The approval row and its answers' receipts; options with their ids and labels, or the form; `expires` | — |
| `GET /api/approvals/{id}/request` | R11 | The whole request as text | One request |
| `GET /api/agents?project=&intent=` | R12 | Agent lines, with the situations of 7.1 computed (closing, sidecar not answering, harness still running, previous run's leftovers count) | Live agents: all (200 at most in the year set); closed ones paged at 50 |
| `GET /api/agents/{id}` | R12 | One agent's line | — |
| `GET /api/agents/{id}/output?after=&before=&end&raw=` | R13 | A page of output rows (mapped columns), the `seq` read up to; `raw` only on request, for one row or a page | 500 rows or 4 MiB (sidecar.md 7) |
| `GET /api/lines/{id}/diff?commit=` | R17 | The diff, in the line's repository | One diff; large ones paged by file |
| `GET /api/attachments/{id}` | R16 | Row and bytes | — |
| `GET /api/machines` | R3 | Machines, versions, connection, sync state, harness rows, quota, output file sizes, the page machine and a dispute | — |
| `GET /api/machines/{id}/processes` | R19 | Agents' processes and leftovers (section 9), read when asked | One machine |
| `GET /api/machines/{id}/load` | R20 | Samples | The last hour |

### 16.2 Writes

One `POST` per W-row of section 12, each taking the exact target the user saw:
a stop the agent, generation and turn; a close the agent and generation; a sweep the list
(pid, start time, marker) as shown; an approval answer the request and the option id or
the form's answer; a gate answer the gate and pass or fail with text; a post its place, at
most one recipient and the page's draft id (so a retry after a lost answer does not post
twice) **[one-way]**; a resend the original's id; a void the input's id. Each answers at
once with the row written (an input: its id and "not delivered") or the refusal with its
reason code.

### 16.3 Pushed and read

- **One change stream** (`GET /api/changes`, server-sent events; R22): a notice says what
  kind of record changed, with the ids the page needs to know whether its views are
  concerned (a project, an intent, an agent, a place). The user's page only. The page then
  reads; the stream carries no content.
- **Per view, at most one read in flight**; notices that come during a read make one more
  read after it. A hidden tab reads nothing and reads once when shown.
- **An agent's output head** comes on the same stream, only for agents whose output view
  is open (the page tells the service which; at most one notice per 200 ms per agent,
  sidecar.md 3.3).
- **Read when asked, never polled**: processes (R19), the whole request (R11), a diff,
  a long message, `raw`.
- **Read on a timer, while visible**: load, every 15 s on the machines page ([two-way]).
- **Counted on the page only**: the denied card's countdown (from `expires`), "in progress,
  3 min", relative times. They decide nothing.

## 17. Performance (perf.md section 2, N4's items)

| Item | Tier (aim / blocking) | How it is met |
|---|---|---|
| 1 Click, typing, @ completion, expand | 100 / 200 ms | No re-render of a list on typing (the box is its own component); the @ picker filters the agents already loaded; expand reads only a long message's rest |
| 2 Switch to an intent (also the large one) | 200 / 500 ms | Three reads at once: the intent, the last page of its channel, the first page of tasks. The header and channel are usable before the strip is laid out |
| 3 Open a channel (the long one) | 200 / 500 ms | The last 50 by the covering index; windowed. The spike met the blocking tier at 297 ms p95 and missed the aim: instrument the list's mount and bottom alignment first (its recommendation), then try drawing the first page without waiting for the library's settle |
| 4 Open a task thread (the long one) | 200 / 500 ms | As item 3 |
| 5 Open a task's detail | 200 / 500 ms | One read; the diff and long notes read when asked |
| 6 Own message shown "not delivered" | 100 / 200 ms | Drawn from the page's draft at send, replaced by the written row by its draft id |
| 7 "Not delivered" → delivered, one machine | 100 / 300 ms | The change stream's notice for that place; the read of the newest page only |
| 9 Someone's message shown, one machine | 300 ms / 1 s | The same; the list appends without moving the reader |
| 11 Paging up 50 | 300 ms / 1 s | `firstItemIndex` lowered by the page's count in one update (the spike: 33 ms, no displacement) |
| 12 Scrolling 10 s | No dropped frame / ≥ 30 fps, no frame over 100 ms | Windowed lists everywhere (channel, thread, output, sidebar, tasks, merges); Markdown rendered only for drawn rows; images sized before they load |
| 13 First open to usable | 2.5 / 5 s | The sidebar and the current view's reads first; Mermaid, diff2html, the graph library and the layout loaded when first needed; no work on open over 50 ms |
| 14 Agent output, written → shown (one machine) | 500 ms / 2 s | The `head` notice, then a read after the last `seq`; deltas join into the growing block |
| 15 Partial refresh | as 9 | Notices name the intent or place; only that view reads. The script counts the requests |
| 16 Workflow first layout, large intent | 1 / 1.5 s | Laid out in a Web Worker (`@antv/layout`'s dagre); a placeholder until then; no long task on the main thread |
| 20 (page half) 200 messages a second | items 6, 7, 9 hold | Coalesced notices; one read per view in flight |
| Many things changing at once (60 intents, 20 changes a second) | items 1, 2, 3, 12 hold | The sidebar re-reads once per burst, not per notice; rows keyed so only changed rows draw |

Measured as perf.md section 5 says: Playwright scripts under `frontend/web/perf/`, marks
only with `?perf=1`.

## 18. What is not in N4

- Across machines for real: fetching another machine's output, attachments and diffs
  (P7, P8, P11), pairing a machine, repair's exchange (N5). The page shows those states
  from what is recorded; N5 makes them happen.
- Changing the page machine from the page (it is `workriver serve`, L2 to L4).
- Search of messages, reactions, editing, deleting, direct messages, presence, push
  notifications to a phone, several devices, pins (chat.md 8).
- Find within an agent's output.
- The code layer's file tree (the present `CodeLayer`): a line's and a commit's diff only.
- A merge queue's order, a turn, sending back (decision 74).
- Running a command as the user, a terminal, seating anything.
- A desktop or iOS shell.
- Answering an MCP server's form (refused, decision 91).
- A sandbox agent (README 9.2, later).

## 19. One-way choices in this file

| # | Choice | Why it is costly to change |
|---|---|---|
| P1 | Addresses name objects by id (3.2) | Links get shared and kept |
| P2 | Every chat read and mark-read carries the page machine (number and machine) | chat.md 3.3; a page loaded under another is refused |
| P3 | The service computes the five states, the reasons and the resend's eligibility; the page never works them out from rows | One place for the rules; the page shows what R24 returns |
| P4 | Every write names the exact target the user saw (generation, turn, request, process list) | inputs.md 2.4; a stale click must never act on what the user did not see |
| P5 | A post carries the page's draft id, and the service writes one message per draft id | A retry after a lost answer must not post twice |
| P6 | The change stream carries ids and kinds, never content; the page reads | Scope stays in the reads (chat.md 4 `subscribe`) |

Everything else here is two-way: layout, words, colours, numbers, the library that windows
lists.

## 20. Reading questions, for the manager

Not the user's to decide: places where the merged text is unclear for the page, with the
reading this file takes.

1. **"Leftover processes in three kinds"** (README 8, N2's acceptance). sidecar.md 6.3 has
   two groups (an agent's processes, leftovers) and marks "found by the second marker";
   a close's outcome has three lists (ended, alive, unverifiable). This file shows the two
   groups with the mark, and the close's alive and unverifiable on the agent. If "three
   kinds" means something else, say what.
2. **The change notice's content.** chat.md 4 says a chat notice "says only which kind of
   chat record changed". Item 15 wants only that view's requests. This file asks the
   notice to carry the place (it is the user's page alone, so nothing is filtered). If
   that is a change to chat.md 4's text, it is small and needs the designer's word.
3. **A question card's answer.** sidecar.md 5.5: "cannot be confirmed until N2.4 verifies
   which frames establish that the answer was taken". The page shows "in progress" until
   the receipt ends; there is no approval reason code that shows "cannot be confirmed",
   so the five states hold as they are.
4. **The user's reach to a worker.** No user row starts or resumes a worker (T17 is the
   teamlead's). Decision 95 says a force-ended agent's line shows a start button; for a
   worker this file shows none. OPEN 6 asks the user.
5. **The slice that builds the local API**: section 16 is its list. Nothing of it exists.

## 21. OPEN, for the user

In asking order. Each has a recommendation; the mock draws it.

1. **The page's columns.**
   (a) Three columns: the sidebar, the channel, and a side panel for a thread, a task or
   an agent's output, which opens beside the channel. **Recommended**: the conversation
   stays in view while you look at a task or an agent.
   (b) Two columns: a thread or an agent replaces the channel, with a back arrow.
   Simpler, less on screen.
2. **Where an intent's workflow goes.**
   (a) A strip above the intent's channel that folds, its height dragged. **Recommended**:
   the state of the work stays in sight; folded it is one line.
   (b) A tab beside the channel ("channel" | "workflow"). More room for each, one at a
   time.
3. **What "needs you" lists.**
   (a) Only what README says needs you: gates waiting, approvals and cards pending,
   messages to you not read.
   (b) Those, and a quieter group of problems only you can resolve: a manager stopped
   after a failed launch, an agent whose sidecar does not answer, a close that left
   processes running, a message that cannot be confirmed, leftovers on a machine.
   **Recommended**: each of these waits for you and nobody else, and today's page lists
   stuck agents the same way.
4. **Sound and desktop notification.**
   (a) As today: off by default; a switch in settings; on, a new row in "needs you"
   sounds and shows a notification while the page is open. **Recommended**.
   (b) None in this version.
5. **When a message counts as read.**
   (a) When it has been on screen while the tab is visible. **Recommended**: what you saw
   is read, what you did not is not.
   (b) When you open its channel or thread, whether you scrolled to it or not.
   (c) Only by "mark read".
6. **A worker you force-ended or closed.** You have no command that starts a worker; its
   teamlead resumes it.
   (a) Its line shows no start button, and says "its teamlead can resume it".
   **Recommended**: no new right for the user, and the teamlead decides about its
   workers, as everywhere else.
   (b) Give you "resume" on a worker (a new permission row, like the teamlead's).
7. **The look.**
   (a) Keep today's: the dark sidebar, the river colours, the system font.
   **Recommended**: you know it, and its colour rules carry over.
   (b) A new look, designed for this page.
