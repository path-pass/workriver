# next: rows that do not move

Status: a proposal, revised after two reviews; nothing built. Its rules go into
[page.md](page.md) (5.3, 6.2, 10, 11) before the branch is merged, and this file is removed.

## 1. In one page

The data of this page changes by itself; rows grow, come and go, and what is under the pointer moves.
Three known faults:

1. A click on a line's button is **lost** when a line above it changes height between press and release.
2. A click aimed at Close lands on Stop turn, because the buttons' places depend on the state.
3. On the machines, "Remove" in an open "⋯" menu leaves the window when the card above fills in.

**The rule: in the places this round builds, nothing the user can press changes its place unless the user
acts.**

| | | Settles |
|---|---|---|
| R1 | **A row has one height.** The same lines in every state: an absent text leaves its line empty, a long one is cut and whole one act away | 1 |
| R2 | **Each act has one place.** Not offered, its place is empty; no other act ever stands there | 2 |
| R3 | **A group keeps its rows and their order while it is open**; their states stay live. One control says that the list differs and redraws it | 1 |
| R4 | **What fills in late has its room from the start**, or stands after every control it could push | 3 |

**What this round covers**

| | Places |
|---|---|
| **Designed fully here, built now** | The agents list with its state block (3), what a press does (4), the machine cards (5), the connection bar (6), the rule's test (7) |
| **The same rules, built after those are in use** (8.1) | The left column, to-dos, merges, project settings, recipients' menu, go to, needs you, the title line, the line key, an agent's waiting list |
| **Not covered** (8.2) | The conversation, an agent's output, the flow. A click there can still be lost or land on something else |

**Measured** in Chromium and WebKit, in en, zh-CN and ja, on drawings made from the page's own elements.
They show places and look; they are not working code.

| One change of data | Today | Drawn |
|---|---|---|
| Agents list, 1440 and 700 px: rows and buttons that moved | 16 of 16 | 0 of 35 |
| Machines, "Remove" in the open menu, 1440 and 1000 px | 306 to 362 px, out of the window every time | 0 |
| Inside the open card: "remove harness"; "read again" | 54 to 72 px; 94 to 130 px | 0; 0 |
| The connection bar comes (imitated on the machines page): buttons that moved | 18 of 20 | 0 of 20, in both forms of 6 |

## 2. What others say

Read in their documentation on 2026-12-25; **no product was observed in use**. Each says what stands here
and no more.

| Source | Its words | About |
|---|---|---|
| [web.dev, CLS](https://web.dev/articles/cls) | "A layout shift is only bad if the user isn't expecting it." Shifts within 500 ms of input are flagged "so they can be excluded from calculations" | What a shift is, and how it is scored; the 500 ms is a rule of the score, not of design |
| [web.dev, Optimize CLS](https://web.dev/articles/optimize-cls) | "layout shifts can be avoided by reserving the space for them in the initial layout" | Late content |
| the same, **new content** | "Have the user initiate the load of new content, so they are not surprised by the shift (for example with a "Load more" or "Refresh" button)." "Seamlessly load the content offscreen and overlay a notice to the user that it's available" | New rows: the user brings them in, or is told they are there |
| the same | "Remember to disable any links and controls until the transition has completed to prevent accidental clicks or taps while the new content is coming in." | Content being replaced |
| [GitHub Primer, data table](https://primer.style/product/components/data-table/guidelines) | "Ideally, the height of the cell will not change once the data is loaded." "Content truncation is available as a last resort when column widths are set." | The first is about the placeholder shown while loading, not about later changes |
| [IBM Carbon, disabled states](https://carbondesignsystem.com/patterns/disabled-states/) | "In a temporarily disabled scenario the component should never fully disappear from the user's view." | An act not offered now |
| [IBM Carbon, overflow content](https://carbondesignsystem.com/patterns/overflow-content/) | "Truncation should not be used on page headers, titles, labels, error messages, validation messages, or notifications." | Cutting text |
| [GitLab Pajamas, table](https://design.gitlab.com/components/table/) | "A table row can include additional actions in the far-right column." "These actions should be visible at all times rather than showing on-hover." | Where a row's acts stand |
| [PatternFly, table](https://www.patternfly.org/components/table/design-guidelines) | "If a row includes actions (like an options menu), they should always be placed in the final column." | The same |
| [Elastic EUI, table layout](https://eui.elastic.co/docs/components/tables/layout-guidelines/) | "Predefined value columns like status badges displaying one of the known values, should set minWidth to fit the longest possible value without truncating." | Room for the longest known value |
| [WCAG 2.5.2](https://www.w3.org/WAI/WCAG22/Understanding/pointer-cancellation.html) | "completion of the function is on the up-event, and a mechanism is available to abort the function before completion" | What a press is (4) |

Scroll anchoring adjusts for "changes outside of the viewport"
([MDN](https://developer.mozilla.org/en-US/docs/Web/CSS/Guides/Scroll_anchoring/Overview)); it does not promise to keep
a given button in place, and Safari has it only from version 27.

**Taken from them**: reserved room; new rows brought in by the user with a notice; acts in a fixed place,
always shown; an act that ends on the release and can be aborted.

**This product's own choices, which no source asks for**
- One height for every row, in every state, for as long as the list is open.
- A strip for the connection that is always there (6).
- *An act not offered is absent, its place kept*, against Carbon. Both were drawn: dimmed, every line
  carries four buttons, two or three of them dead, and the one that works is hard to find.
- *A failure's reason is cut in the list*, against Carbon. That something failed is never cut (3.1); the
  reason can be a paragraph, and room for it on every line would halve the list.

## 3. The agents list

### 3.1 The line (R1)

Always these four, 113 px at the default width (today 97 to 191):

1. **Name**: mark, name, role, start number, "copy id" on hover. As today.
2. **State**: the state's words in their colour, cut with "…".
3. **What to know**, left to right:
   - **How the user's last act on this line ended**, when it did not do what was asked; it goes with the next act:
     - **"not done"**, orange: the act was refused, or the stop or close ended without effect.
     - **"turn 7 ended"**, in the plain ink: the turn the user asked to stop had ended by itself. This is no
       failure, and it names the turn that was asked for, so the turn now running, which the line above shows
       as working, is never taken for stopped.
   - **"may be stuck"**, orange, as today past 30 s.
   - One more fact in its colour, cut with "…"; "+N" for the others stands at the end of line 2. In this
     order: a stop or close not delivered because the agent cannot be reached (orange, with its words); held at
     an unconfirmed message; the machine cut off; the harness cannot be used; its file is older; leftovers; another stop or close; the
     note; blind.
   - At the right end, in its own place, "N waiting", which opens the waiting list as today.

   The first two are never cut and never counted in "+N"; the third gives way. Drawn at their longest ("turn 127
   ended", "may be stuck", "12 waiting") they fit in the three languages, at the default width and at 700 px.
4. **The acts** (3.2).

### 3.2 The acts (R2)

Four places, in this order: **Close, Stop turn, Start again, End processes**. Close first, since most states
offer it. When each is offered does not change (page.md 5.3, 10).

- "End its processes" and "End these processes" become **"End processes"**: both open the output, where the
  processes are ended. Japanese "もう一度起動" becomes "再起動". So the four fit on one line at the default
  width in all three languages. Where they do not (en, and ja in Chromium, in a narrow window) they take two lines on
  **every** line of the list (141 px): the height never depends on the state.
- All four are always laid out. One not offered is not drawn and takes no focus and no click.

### 3.3 The whole text

- **On the line**: hover or focus on the name shows every fact whole, in today's hint. It can be pointed at,
  stays until the pointer or the focus leaves, and Escape closes it.
- **The state block**, at the head of the output that a click or Enter on the name opens. Its height is always
  the same, and it has two parts:
  - **One line for the link to the held message, in its own place**, empty while there is none.
  - **Three lines for every fact, whole**, which scroll by themselves. Whatever grows or wraps there cannot
    move the link. This part takes the focus, scrolls by the arrow keys, and Escape returns the focus to the
    name.
- **The link keeps the message it was drawn with** (R3). A press takes that message's id and opens that message,
  never another. When the agent is held at another message, or no longer held, the link stays as it is, the
  facts below say what holds now, and "redraw" comes at the right end of the line, in its own place: the user
  brings in the new target, or the empty line. Opening another agent's output draws it anew.
- **For a screen reader** the line's text is whole, only its drawing is cut, and the name is described by it.
  One quiet live region for the list says, with the agent's name, a "not done" with its reason, a "turn 7
  ended" and a "may be stuck" when they appear, wherever the focus is and whether or not an output is open;
  and, for the agent whose output is open, its whole text when a fact changes. Not when only a counted time
  moves on.

What changes for the user: the link to the held message moves into the state block, one click further.
Inside a sentence it has no fixed place, since the words before it change.

### 3.4 The groups (R3)

- The live lines above, the closed ones folded below, as today.
- **Each group keeps its members and order while the view is open.** An agent that closes stays among the
  live ones with its state; one that starts is not put in. States stay live.
- **One control**, "list changed (2): redraw", at the right end of a row above the lines whose place is always
  there. It shows when the list differs from what is drawn, also when nothing is new. **Its number counts the
  agents that would come, go or change group**; when only the order differs it stands without a number.
- Redrawing happens in place: both groups anew, in the order of today (teamlead first, then by name), the
  fold and the picked agent as they were. Opening the view again does the same.
- "closed (6)" counts the lines of that group as drawn; the control says the rest.

## 4. What a press does

The hold of a pressed line (`useHeldWhilePressed`, about 45 lines) is removed: R1 to R3 keep the button in its
place, also against the lines above, which the hold never covered. Its other work, that the act done is the
one the user saw, is said here. It holds for every act of an agent's line.

1. **The press records its target**: the line, the act, the start and the turn shown. A press is the primary
   button going down on the act, or Space or Enter on it.
2. **The act keeps its button** while its press is recorded or it has the focus, also when it is no longer
   offered: the same element, in its place.
3. **Only the click that ends that press does the act, once, on the recorded target**, and clears the
   record. The click must reach the button itself: one that the browser gives to an element around it does
   nothing.
4. **Whatever else ends the press does nothing and clears the record**: a release elsewhere, a cancel, a
   context menu, the window or the button losing the focus. So no later click finds an old target.
5. **An activation with no press before it** (a screen reader, a voice command) takes what the line shows at
   that moment, and goes the same way.
6. **What the record guarantees is not the same for every act:**
   - **Stop turn and Close are bound to the target the press took.** The request names its start (a stop its
     turn too), and the service refuses one that has expired, as today. Neither ever reaches a newer start or
     turn.
   - **"Start again" asks to start this agent**, whichever start came last. Its request names none. The page
     stops only a press it **knows** to be stale: if the line shows another start than the recorded one, or no
     longer offers the act, no request is sent and the line says so ("not done", with the reason).
     **The limit**: a start made elsewhere that the page has not yet received is not known to it, so the request
     is sent, and what comes of it is the service's answer. That window begins at the page's last update, not at
     the press.

Close asks first: its dialog is opened with the recorded target and names it, as today. "End processes" only
opens the output of the recorded line. An open "⋯" menu keeps following its button, as the user decided. The
tests of the hold stay as cases of these six rules (7).

## 5. The machine cards (R1, R4)

- **A card's head has one height**: its name row and one line, cut. The line shows the newest refusal (of
  the connection or of a command) in orange, else the connection's words; "+N" counts what it leaves out.
- **The open card is a region of fixed height** (420 px drawn; at most 60 % of the window) that scrolls
  inside. The width of its scrollbar is always reserved. Only the user opens a card, so only the user moves
  the cards below it.
- **Inside, from the top. Nothing above a control changes its height:**

| Part | What keeps it still |
|---|---|
| The connection and refusals, whole | Three lines of room, scrolls inside, takes the focus |
| Load | Fixed room, a line for a failed reading included. Its "try again" has a place in the head row |
| Harnesses | "Add harness" in the head row; one line per harness, long cells cut and whole in a hint on hover and focus. An expired sign-in of a harness not in the table is said in the first part. The rows are those of the opening (R3) until the user adds or removes one |
| Processes | Head row with "read again", "pick all", "end N" and the redraw control, each in its place; "try again" of a failed read is "read again". Then the list: agents, leftovers, sweeps, the sentence |
| Output files | Last; no controls |

- **The processes are read as today**: when the card opens, by "read again", and by themselves when the
  connection comes back (page.md 6.2 does not change). What is settled here is how an answer is drawn:
  - **While a reading runs, or after it failed**, the rows stay; their boxes, "pick all" and "end N" are
    disabled. An old selection stays visible and cannot be used until it is confirmed.
  - **The answer of the reading at reconnection updates the rows in place, by the process's identity**: its
    pid and its start time together, never the pid alone. A process found again is confirmed: its box and
    its selection hold again. One that is gone, or whose pid now belongs to another process, keeps its row,
    marked "gone"; its selection is taken off and it cannot be selected.
  - **New processes, or another order, wait** behind "list changed (2): redraw", in its own place in the head
    row; the number counts the processes that would come or go. "Pick all" and "end N" count only confirmed
    rows that are drawn.
  - "Read again" is the user's own act: its answer draws the list anew. So does the first answer of a card that
    had no list yet.
- The page keeps its cards while it is open (R3): a machine added elsewhere is told by the same control, in
  the row of "+ machine".
- **The whole text**: hover or focus on the card's name shows its head's line whole; opening the card shows
  it in the first part. A refusal that appears is said by the page's live region, with the machine's name.

## 6. The connection bar

Today a bar comes at the top and pushes the whole page down: 26 px, more when it holds the button
"Reload" or a text that wraps. It pushes the two places above too, so it belongs to this round. Drawn:

| | A strip, always there | A notice over the page |
|---|---|---|
| Where | The foot of the page, over all columns; in a narrow window under the row of places | Over the foot of the middle, centred |
| Size | 32 px, the height "Reload" needs; one line, cut, whole on hover and focus | As its text |
| When all is well | "connected", quiet | Nothing |
| Pushes | Nothing | Nothing |
| Covers | Nothing | What lies under it, for as long as the outage or the pause lasts: rows of a list, in a narrow window the message box |
| A press during its coming | Unharmed | Lost if it was under it; when it holds "Reload", the click can land on that |
| Costs | 32 px of height always | No height |

**Recommended: the strip.** The notice still puts something new under the pointer, and a pause can last long.
What the bar says, and which message goes first, does not change (page.md 11).

## 7. How it is held: the rule's test

One page test over a table of places, in both browsers. A new place is a new row of the table. Each row gives:
how to open the place, the control to press, the change of data, and the sign that the change is drawn,
which is awaited before anything is judged.

**The places.** The boxes of all controls before and after the change, without any input: a control in both has
the same box to half a pixel; no control stands where another stood; the scroll positions of the page and of
the regions inside it are the same. A control may go, its place empty.

**When the change comes.** With the pointer on the control:

| The change comes | Then | Expected |
|---|---|---|
| After the aim, before the press | press and release | The same point hits the same control, the same element; the outcome is on what the line shows at the press, or, its place empty, nothing |
| After the press, before the release | release | The outcome is on the recorded target |
| After the press | slide off and release; or cancel; or lose the focus | A cancel, below |

The same by Space and Enter. An activation with no press before it has no moment to put a change into: its case
only checks that it takes the target of that moment.

**What came of it is judged by the kind of outcome.** The requests alone do not tell: a refusal by the page and a
click that was lost both send none.

| Outcome | What is checked |
|---|---|
| **Sent** | One request, with the recorded target; and, where the service must refuse it, its answer and what the line then says |
| **Refused by the page** | No request, **and** the reason is seen on the line and said by the live region |
| **A dialog or a place opened** | The agent and start the dialog names, or the agent or message that was opened; for a dialog, then the request after confirming, as in "sent" |
| **A cancel** | No request, no dialog, nothing opened; and the next activation has the right target |

"Start again" is tested to the extent of section 4: a start the page has received stops the press; for one it has not
received the test expects the request, and what the line says after the service's answer.

**Cases the table must have**, besides one per place:
- The state block's link: the facts beside it grow and wrap; message A gives way to message B before
  the press, and during it. The link does not move, A opens, and B only after "redraw".
- A stop whose turn has ended, with no output open and "may be stuck" on the same line: "turn 7 ended" is seen
  uncut, is said, is not in "+N", and the running turn is not shown as stopped.
- The processes at reconnection: one found again, one gone, one pid with another start time, one new; a
  selection from before is unusable until the answer, and "end N" then names only the confirmed ones.

**Counter-examples**, which the test must turn red on: a control's element replaced by another in the same
box; a list scrolled by the product by some pixels.

Boxes and not the browser's layout-shift entries, which only Chromium has. The first part, measured by hand on
today's agents list, finds 16 of 16 moved, so it is red there. The test itself is not written yet.

## 8. The other places

### 8.1 Following the same rules, later

After sections 3 to 6 are in use and seen. No new rule; until then these places are as exposed as today.

- **Left column.** The manager's line and an intent's row keep one height, with "not done" short and never
  cut; the picked row has room for its note. The whole text by the name's hint, by keyboard too, and
  announced as in 3.3. Projects and intents stay as at the opening, with the redraw control.
- **To-dos and merges.** Two lines of text for every to-do; a merge's people on one line; rows as at the
  opening.
- **Project settings, recipients' menu, go to.** The rows of the moment it was opened; typing draws anew.
- **Needs you.** It keeps its rows already; a settled row keeps its height as well.
- **Title line.** The machine has its place at the right, not after the title.
- **Line key.** Entries of one width, cut, those of the opening; a new one joins by the redraw control.
- **An agent's waiting list.** A row that was taken stays, settled; a refusal has its room; what stands above
  it gets its room.

### 8.2 Not covered, and what can happen there

Each gets its own short design and its own question to the user when its turn comes.

- **The conversation** follows new messages while the reader is at its end. *Before a press*: the pointer is on
  "reply" of one message, a new one arrives, and the press lands on another message's button. *During a
  press*: the button moves away and the click is lost. "Take back" is exposed in the same way, and moves
  sideways too when the words before it change.
- **An agent's output** follows its end as well, with the same two risks, and moves by hundreds of pixels at
  once while an agent writes. The state block above it, with its link, is
  covered; the processes and what follows are not.
- **The flow** is laid out anew when a task or a dependency is added. A node can leave the pointer before or
  during a press, and another node can stand there: the click opens the wrong task, or nothing. To weigh
  then: the user starts a new layout.

## 9. What it costs

Estimates, with tests:

| Slice | Files | Lines changed |
|---|---|---|
| 1. The rule's test; the agents list, its state block, the press | `agents/AgentLine.tsx`, `acts.tsx`, `View.tsx`, `line.ts`, `output/Output.tsx`; `useKept` moved out of `attention/Needs.tsx`; three dictionaries; `e2e/` | about 750 |
| 2. The machine cards | `machines/Machines.tsx`, `Card.tsx`, `Load.tsx`, `Processes.tsx` | about 300 |
| 3. The connection bar | `app/Connection.tsx`, `App.tsx` | about 60 |

Tests that change: `e2e/agents.spec.ts` and `e2e/menus.spec.ts` (what a line shows; the cases of the hold
become cases of section 4), `agents/view.test.tsx`, `projects/manager.test.tsx`, `e2e/manager.spec.ts`,
`e2e/machine-states.spec.ts`, `e2e/machines.spec.ts`, `machines/page.test.tsx`, `app/connection.test.tsx`.

**What it costs the user**: lines are higher (113 px; an idle agent's is 97 today), so fewer fit; a reason is
read whole only one act away; a list left open is not in its order until it is redrawn.

## 10. Questions for the user

1. **The look**: rows of one height, a reason cut to one line with the whole one act away, each button in a
   fixed place that stays empty when it does not apply. *Recommended: yes.*
2. **The connection bar**: a strip of 32 px always kept at the foot, a notice over the page, or left as it
   is? *Recommended: the strip.* Left as it is, it goes on pushing everything when the connection goes or
   comes back.
3. **A new agent while the list is open**: told by "list changed (1): redraw", or put at the end at once?
   *Recommended: the control*, as the user chose for "needs you". Adding at the end is safe only where
   nothing stands below, and the closed agents stand below the live ones.
